#Requires -Version 5.1
<#
.SYNOPSIS
    Kiểm tra khói (smoke test) bản Windows của Radio Video Studio.

.DESCRIPTION
    Chạy trên máy Windows đã giải nén gói phát hành hoặc đã build từ source.
    Từng bước in [PASS] / [FAIL]; có bước FAIL thì mã thoát khác 0.

      1. --version   : file chạy mở được và in đúng phiên bản.
      2. --check     : ffmpeg + ffprobe chạy được (in rõ CÓ / KHÔNG CÓ);
                       thiếu thì in luôn hướng dẫn cài (winget) của app.
      3. công cụ     : ffmpeg + ffprobe để tạo media mẫu: lấy từ PATH, không
                       có thì dùng binary cạnh file chạy (app tự tải sidecar
                       khi --check ở bước 2) hoặc file app đang dùng (in ở bước 2).
      4. media       : ffmpeg tự sinh 1 video + 1 audio mẫu.
      5. server      : chạy nền ở cổng 3011 (RVM_PORT), dữ liệu tạm riêng,
                       không tự mở trình duyệt (RVM_NO_OPEN).
      6. /api/health : server trả lời.
      7. POST /api/jobs : tạo job xuất từ 2 file mẫu.
      8. đợi         : hỏi /api/jobs/{id} tới khi job kết thúc.
      9. mp4 + ffprobe : file mp4 tồn tại trong kho của job và ffprobe đọc được.
     10. tắt server  : luôn thực hiện, kể cả khi có bước lỗi.

.PARAMETER Dir
    Thư mục chứa radio-video-merger.exe — dùng để chạy từ thư mục khác thư
    mục exe. Bỏ trống: target\release cạnh repo, rồi thư mục của script.
.PARAMETER Exe
    Đường dẫn file exe (thay cho -Dir).
.PARAMETER Port
    Cổng server thử nghiệm (mặc định 3011 để không đụng app đang chạy ở 3000).
.PARAMETER TimeoutSec
    Thời gian đợi tối đa cho job xuất (giây).
.PARAMETER Keep
    Giữ thư mục làm việc tạm (media mẫu, dữ liệu, log) sau khi chạy xong.
    Mặc định: lỗi thì giữ, thành công thì xoá.

.EXAMPLE
    powershell -ExecutionPolicy Bypass -File .\scripts\win_smoke.ps1

.EXAMPLE
    powershell -ExecutionPolicy Bypass -File .\scripts\win_smoke.ps1 -Dir C:\Tools\radio-video-studio-0.9.0-windows-x64

.EXAMPLE
    pwsh -File .\scripts\win_smoke.ps1 -Exe .\radio-video-merger.exe -Port 3012
#>
# Thông báo in thẳng ra màn hình bằng Write-Host (có màu, không lẫn vào giá trị
# hàm trả về) — script chạy trên console nên cố ý dùng vậy (tắt cảnh báo lint).
[Diagnostics.CodeAnalysis.SuppressMessageAttribute("PSAvoidUsingWriteHost", "")]
[CmdletBinding()]
param(
    [string]$Dir = "",
    [string]$Exe = "",
    [int]$Port = 3011,
    [int]$TimeoutSec = 600,
    [switch]$Keep
)

$ErrorActionPreference = "Stop"
$scriptDir = Split-Path -Parent $PSCommandPath
$script:results = New-Object System.Collections.Generic.List[object]
$script:server = $null
$script:work = $null
$script:http = $null

# File chạy in tiếng Việt dạng UTF-8. Windows PowerShell 5.1 giải mã stdout
# của lệnh ngoài theo bảng mã console (thường 437/1258) → thành ký tự rác.
# Đặt về UTF-8; host không có console (đặt được nhưng ghi không ra) thì bỏ qua —
# mọi quyết định PASS/FAIL dựa vào mã thoát và chữ ASCII, không phụ thuộc dòng này.
try {
    [Console]::OutputEncoding = [System.Text.Encoding]::UTF8
} catch {
    Write-Verbose "không đặt được bảng mã console: $($_.Exception.Message)"
}

function Pass([string]$msg) {
    $script:results.Add([pscustomobject]@{ ok = $true; msg = $msg })
    Write-Host "   [PASS] $msg" -ForegroundColor Green
}

function Fail([string]$msg) {
    $script:results.Add([pscustomobject]@{ ok = $false; msg = $msg })
    Write-Host "   [FAIL] $msg" -ForegroundColor Red
}

function Skip([string]$why) {
    Fail "bỏ qua — $why"
}

function Head([string]$title) {
    Write-Host ""
    Write-Host "== $title" -ForegroundColor Cyan
}

# Chạy lệnh ngoài, gom cả stdout lẫn stderr thành chuỗi. Windows PowerShell 5.1
# biến mỗi dòng stderr của lệnh ngoài thành ErrorRecord nên tạm đặt Continue.
function Invoke-Native([string]$filePath, [string[]]$arguments) {
    $old = $ErrorActionPreference
    $ErrorActionPreference = "Continue"
    $code = -1
    try {
        $lines = & $filePath @arguments 2>&1
        $code = $LASTEXITCODE
    } catch {
        Write-Verbose "lệnh ngoài không chạy: $($_.Exception.Message)"
        $lines = @($_.Exception.Message)
    } finally {
        $ErrorActionPreference = $old
    }
    $text = ($lines | ForEach-Object {
            if ($_ -is [System.Management.Automation.ErrorRecord]) { $_.Exception.Message } else { [string]$_ }
        }) -join "`n"
    return [pscustomobject]@{ Code = $code; Text = $text.Trim() }
}

# Tìm binary ffmpeg/ffprobe để tạo media mẫu / đọc output: ưu tiên PATH,
# không có thì lần lượt thử (a) đường dẫn in ở bước 2 từ `--check`, (b) cạnh
# file chạy — khi `--check` chạy, app tự tải sidecar ffmpeg.exe/ffprobe.exe
# về cùng thư mục exe (xem src/ffmpeg/sidecar.rs), (c) `bin\` cạnh file exe.
# Trả về đường dẫn đầu tiên tồn tại, hoặc $null.
function Find-Tool([string]$name, [string]$fromCheck, [string]$exeDir) {
    $exeName = if ($PSVersionTable.PSVersion.Major -le 5 -or $IsWindows) { "$name.exe" } else { $name }
    $candidates = @()
    $cmd = Get-Command $name -ErrorAction SilentlyContinue
    if ($cmd) { $candidates += $cmd.Source }
    if ($fromCheck) { $candidates += $fromCheck }
    $candidates += (Join-Path $exeDir $exeName)
    $candidates += (Join-Path (Join-Path $exeDir "bin") $exeName)
    foreach ($c in $candidates) {
        if ($c -and (Test-Path -LiteralPath $c -PathType Leaf)) { return $c }
    }
    return $null
}

function Find-Exe([string]$wantExe, [string]$wantDir) {
    if ($wantExe) {
        if (-not (Test-Path -LiteralPath $wantExe -PathType Leaf)) { throw "Không thấy file chạy: $wantExe" }
        return (Resolve-Path -LiteralPath $wantExe).Path
    }
    $candidates = @()
    if ($wantDir) {
        if (-not (Test-Path -LiteralPath $wantDir -PathType Container)) { throw "Không thấy thư mục: $wantDir" }
        $candidates += (Join-Path (Resolve-Path -LiteralPath $wantDir).Path "radio-video-merger.exe")
    } else {
        $root = Split-Path -Parent $scriptDir
        $candidates += (Join-Path $root "target\release\radio-video-merger.exe")
        $candidates += (Join-Path $scriptDir "radio-video-merger.exe")
        $candidates += (Join-Path (Get-Location).Path "radio-video-merger.exe")
    }
    foreach ($c in $candidates) {
        if (Test-Path -LiteralPath $c -PathType Leaf) { return (Resolve-Path -LiteralPath $c).Path }
    }
    throw ("Không thấy radio-video-merger.exe. Chỉ bằng -Dir <thư mục chứa exe> " +
        "hoặc -Exe <file.exe>. Đã tìm: " + ($candidates -join "; "))
}

# GET trả JSON: (Status, Body). Dùng HttpClient với UseProxy = $false để request
# tới 127.0.0.1 không bị proxy hệ thống chuyển hướng.
function Get-Json([string]$url) {
    $resp = $script:http.GetAsync($url).GetAwaiter().GetResult()
    $text = $resp.Content.ReadAsStringAsync().GetAwaiter().GetResult()
    $body = $null
    if ([int]$resp.StatusCode -eq 200 -and $text) {
        try { $body = $text | ConvertFrom-Json } catch { $body = $null }
    }
    return [pscustomobject]@{ Status = [int]$resp.StatusCode; Body = $body; Text = $text }
}

# POST /api/jobs multipart: video (field `videos`) + audio (field `audio`) +
# JSON tuỳ chọn (field `options`) — đúng form trình duyệt gửi.
function Send-Job([string]$baseUrl, [string]$video, [string]$audio, [string]$options) {
    $content = [System.Net.Http.MultipartFormDataContent]::new()
    $cancel = [System.Threading.CancellationTokenSource]::new([TimeSpan]::FromSeconds(300))
    try {
        foreach ($f in @(
                @{ Path = $video; Field = "videos"; Name = "smoke_video.mp4"; Mime = "video/mp4" },
                @{ Path = $audio; Field = "audio"; Name = "smoke_audio.wav"; Mime = "audio/wav" })) {
            $stream = [System.IO.File]::OpenRead($f.Path)
            $sc = [System.Net.Http.StreamContent]::new($stream)
            $sc.Headers.ContentType = [System.Net.Http.Headers.MediaTypeHeaderValue]::Parse($f.Mime)
            $content.Add($sc, $f.Field, $f.Name)
        }
        $so = [System.Net.Http.StringContent]::new($options, [System.Text.Encoding]::UTF8, "application/json")
        $content.Add($so, "options")
        $resp = $script:http.PostAsync("$baseUrl/api/jobs", $content, $cancel.Token).GetAwaiter().GetResult()
        $text = $resp.Content.ReadAsStringAsync().GetAwaiter().GetResult()
        return [pscustomobject]@{ Status = [int]$resp.StatusCode; Body = $text }
    } finally {
        $content.Dispose()
        $cancel.Dispose()
    }
}

function Stop-Server {
    # SupportsShouldProcess để script gọi với -WhatIf/-Confirm được; gọi thường
    # (trong khối finally) thì không hỏi gì.
    [CmdletBinding(SupportsShouldProcess = $true)]
    param()
    if ($script:server) {
        $p = $script:server
        if ((-not $p.HasExited) -and $PSCmdlet.ShouldProcess("PID $($p.Id)", "Tắt server smoke test")) {
            Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue
            $p.WaitForExit(10000) | Out-Null
        }
        $script:server = $null
    }
}

function Show-ToolHint {
    Write-Host ""
    Write-Host "   Cài ffmpeg (kèm ffprobe): winget install Gyan.FFmpeg   (hoặc choco install ffmpeg)" -ForegroundColor Yellow
    Write-Host "   rồi ĐÓNG và MỞ LẠI cửa sổ PowerShell để PATH cập nhật." -ForegroundColor Yellow
    Write-Host "   Không đưa vào PATH cũng được: chép ffmpeg.exe + ffprobe.exe vào cùng thư mục" -ForegroundColor Yellow
    Write-Host "   radio-video-merger.exe (hoặc thư mục bin\ cạnh đó)." -ForegroundColor Yellow
}

$exitCode = 1
$checkFfmpeg = $null      # ffmpeg app đang dùng (in ở bước 2), dùng khi PATH không có
$checkFfprobe = $null
try {
    # Windows PowerShell 5.1 (.NET Framework) không nạp sẵn System.Net.Http.
    try {
        Add-Type -AssemblyName System.Net.Http -ErrorAction Stop
    } catch {
        Write-Verbose "System.Net.Http có sẵn rồi (pwsh/.NET mới): $($_.Exception.Message)"
    }
    $handler = [System.Net.Http.HttpClientHandler]::new()
    $handler.UseProxy = $false
    $handler.UseCookies = $false
    $script:http = [System.Net.Http.HttpClient]::new($handler)
    $script:http.Timeout = [TimeSpan]::FromSeconds(30)

    Write-Host "Radio Video Studio — smoke test Windows (0.9.0)"

    # ---- 1. --version -----------------------------------------------------
    Head "1. Tìm file chạy + --version"
    $exePath = $null
    try {
        $exePath = Find-Exe -wantExe $Exe -wantDir $Dir
        Write-Host "   file chạy: $exePath"
        $r = Invoke-Native $exePath @("--version")
        if ($r.Code -eq 0 -and $r.Text -match "\d+\.\d+\.\d+") {
            Pass "--version (mã thoát $($r.Code)): $($r.Text -replace "`n", " | ")"
        } else {
            Fail "--version: mã thoát $($r.Code), in: $($r.Text -replace "`n", " | ")"
        }
    } catch {
        Fail $_.Exception.Message
    }
    if (-not $exePath) { throw "dừng: không có file chạy để thử" }

    # ---- 2. --check -------------------------------------------------------
    Head "2. --check (ffmpeg / ffprobe)"
    $checkOk = $false
    try {
        $r = Invoke-Native $exePath @("--check")
        $lines = @($r.Text -split "`n")
        $ff = $lines | Where-Object { $_ -match '^ffmpeg\s+:' } | Select-Object -First 1
        $fp = $lines | Where-Object { $_ -match '^ffprobe\s+:' } | Select-Object -First 1
        # Dòng dạng `ffmpeg : <đường dẫn> — ffmpeg version N`: lấy đường dẫn.
        # Regex cũ `(.+?)\s+\S+\s+version` bắt nhầm cả dấu "—" vào cuối
        # đường dẫn → Test-Path sai, fallback không chạy được — đã làm job CI
        # e2e-windows đỏ (ffmpeg chỉ có cạnh exe do sidecar tự tải, không
        # trong PATH). Neo vào chính dấu "—": đường dẫn Windows/Linux không
        # chứa ký tự này nên an toàn.
        if ($ff -match '^ffmpeg\s+:\s*(.+?)\s*—') { $checkFfmpeg = $Matches[1].Trim() }
        if ($fp -match '^ffprobe\s+:\s*(.+?)\s*—') { $checkFfprobe = $Matches[1].Trim() }
        # `--check` thoát 0 = sẵn sàng, khác 0 = thiếu công cụ (0.9.0).
        if ($r.Code -eq 0 -and $checkFfmpeg -and $checkFfprobe) {
            $checkOk = $true
            Pass "ffmpeg : CÓ — $($ff -replace '^ffmpeg\s+:\s*', '')"
            Pass "ffprobe: CÓ — $($fp -replace '^ffprobe\s+:\s*', '')"
            $enc = $lines | Where-Object { $_ -match '^Encoder\s+:' } | Select-Object -First 1
            if ($enc) { Write-Host "   $enc" }
        } else {
            Fail "--check: mã thoát $($r.Code) — ffmpeg/ffprobe KHÔNG CÓ hoặc không chạy được"
            Write-Host $r.Text
            Show-ToolHint
        }
    } catch {
        Fail "--check: $($_.Exception.Message)"
        Show-ToolHint
    }
    if (-not $checkOk) { throw "dừng: app chưa sẵn sàng (xem hướng dẫn ở trên)" }

    # ---- 3. ffmpeg/ffprobe để tạo media mẫu -------------------------------
    Head "3. ffmpeg / ffprobe cho bước tạo media mẫu"
    # CI Windows: winget cài ffmpeg ở BƯỚC TRƯỚC nhưng PATH mới chỉ có trong
    # tiến trình của bước đó — bước này là tiến trình mới nên PATH vẫn thiếu.
    # App đã tự tải sidecar ffmpeg.exe/ffprobe.exe CẠNH FILE CHẠY khi chạy
    # --check ở bước 2, nên Find-Tool (quét cả thư mục exe) vẫn tìm được.
    $exeDir = Split-Path -Parent $exePath
    $ffmpegPath = Find-Tool "ffmpeg" $checkFfmpeg $exeDir
    $ffprobePath = Find-Tool "ffprobe" $checkFfprobe $exeDir
    if ($ffmpegPath -and $ffprobePath) {
        $cmdFfmpeg = Get-Command ffmpeg -ErrorAction SilentlyContinue
        $where = if ($cmdFfmpeg -and $cmdFfmpeg.Source -eq $ffmpegPath) {
            "trong PATH"
        } else {
            "không trong PATH — dùng binary cạnh file chạy (app tự tải khi --check)"
        }
        Pass "ffmpeg: $ffmpegPath ($where)"
        Pass "ffprobe: $ffprobePath"
    } else {
        Skip "không có ffmpeg/ffprobe chạy được để tạo media mẫu"
        Show-ToolHint
        throw "dừng: thiếu ffmpeg/ffprobe"
    }

    # ---- 4. media mẫu ------------------------------------------------------
    Head "4. Tạo media mẫu bằng ffmpeg"
    $script:work = Join-Path ([System.IO.Path]::GetTempPath()) ("rvs-smoke-" + (Get-Date -Format "yyyyMMdd-HHmmss"))
    New-Item -ItemType Directory -Path $script:work -Force | Out-Null
    $video = Join-Path $script:work "smoke_video.mp4"
    $audio = Join-Path $script:work "smoke_audio.wav"
    $r1 = Invoke-Native $ffmpegPath @("-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi",
            "-i", "testsrc2=size=640x360:rate=25", "-t", "5", "-pix_fmt", "yuv420p",
            "-c:v", "libx264", "-preset", "ultrafast", $video)
    $r2 = Invoke-Native $ffmpegPath @("-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi",
            "-i", "sine=frequency=660:sample_rate=44100", "-t", "8", "-ac", "2",
            "-c:a", "pcm_s16le", $audio)
    if ($r1.Code -eq 0 -and (Test-Path -LiteralPath $video) -and $r2.Code -eq 0 -and
        (Test-Path -LiteralPath $audio)) {
        Pass "video mẫu: $video ($((Get-Item -LiteralPath $video).Length) B, 640x360, 5s)"
        Pass "audio mẫu: $audio ($((Get-Item -LiteralPath $audio).Length) B, 8s WAV)"
    } else {
        Fail "ffmpeg không sinh được media mẫu: $($r1.Text) $($r2.Text)"
        throw "dừng: không có media mẫu"
    }

    # ---- 5. server nền ở cổng 3011 ---------------------------------------
    Head "5. Chạy server nền ở cổng $Port"
    $base = "http://127.0.0.1:$Port"
    $dataDir = Join-Path $script:work "data"
    New-Item -ItemType Directory -Path $dataDir -Force | Out-Null
    $portFree = $true
    $listener = $null
    try {
        # Bind thử trước: chiếm cổng thì báo rõ ngay, không đợi server chết.
        $listener = [System.Net.Sockets.TcpListener]::new([System.Net.IPAddress]::Loopback, $Port)
        $listener.Start()
    } catch {
        $portFree = $false
        Fail "cổng $Port đang bị chiếm (đổi bằng -Port <cổng khác>) hay không bind được: $($_.Exception.Message)"
    } finally {
        if ($listener) { $listener.Stop() }
    }
    if (-not $portFree) { throw "dừng: cổng $Port không dùng được" }
    $oldPort = $env:RVM_PORT
    $oldData = $env:RVM_DATA_DIR
    $oldToken = $env:RVM_API_TOKEN
    $oldCors = $env:RVM_CORS_ORIGINS
    $oldNoOpen = $env:RVM_NO_OPEN
    $outLog = Join-Path $script:work "server.out.log"
    $errLog = Join-Path $script:work "server.err.log"
    try {
        # Server con nhận các biến này từ môi trường của script.
        $env:RVM_PORT = "$Port"
        $env:RVM_DATA_DIR = $dataDir
        $env:RVM_API_TOKEN = $null           # smoke test không cần token
        $env:RVM_CORS_ORIGINS = $null
        $env:RVM_NO_OPEN = "1"                # không tự mở trình duyệt
        $start = @{
            FilePath = $exePath
            WorkingDirectory = (Split-Path -Parent $exePath)
            PassThru = $true
            RedirectStandardOutput = $outLog
            RedirectStandardError = $errLog
        }
        # -WindowStyle chỉ có trên Windows (pwsh trên Linux/macOS từ chối).
        if ($env:OS -eq "Windows_NT") { $start.WindowStyle = "Hidden" }
        $script:server = Start-Process @start
        Start-Sleep -Seconds 2
        if ($script:server.HasExited) {
            Fail "server thoát ngay (mã $($script:server.ExitCode)). stderr: $(Get-Content -LiteralPath $errLog -Raw)"
        } else {
            Pass "server đang chạy (PID $($script:server.Id)), dữ liệu: $dataDir"
        }
    } catch {
        Fail "không khởi động được server: $($_.Exception.Message)"
    } finally {
        $env:RVM_PORT = $oldPort
        $env:RVM_DATA_DIR = $oldData
        $env:RVM_API_TOKEN = $oldToken
        $env:RVM_CORS_ORIGINS = $oldCors
        $env:RVM_NO_OPEN = $oldNoOpen
    }
    if (-not $script:server -or $script:server.HasExited) { throw "dừng: server không chạy" }

    # ---- 6. /api/health ---------------------------------------------------
    Head "6. GET /api/health"
    $healthy = $false
    $deadline = (Get-Date).AddSeconds(60)
    while ((Get-Date) -lt $deadline) {
        if ($script:server.HasExited) { break }
        $h = $null
        try { $h = Get-Json "$base/api/health" } catch { $h = $null }
        if ($h -and $h.Status -eq 200 -and $h.Body -and $h.Body.ok) {
            $healthy = $true
            Pass ("GET /api/health -> 200, version " + $h.Body.version + ", ffmpeg: " + $h.Body.ffmpeg +
                ", queue: " + ($h.Body.queue | ConvertTo-Json -Compress))
            break
        }
        Start-Sleep -Milliseconds 500
    }
    if (-not $healthy) {
        $errText = ""
        if (Test-Path -LiteralPath $errLog) { $errText = Get-Content -LiteralPath $errLog -Raw }
        Fail "server không trả lời /api/health trong 60s (đã thoát: $($script:server.HasExited)). stderr: $errText"
        throw "dừng: server chưa khoẻ"
    }

    # ---- 7. tạo job -------------------------------------------------------
    Head "7. POST /api/jobs (video 5s + audio 8s, preset original)"
    $jobId = $null
    try {
        # fit_mode chỉ nhận cover / pad / blur (server từ chối giá trị khác).
        $options = '{"presets":[{"id":"original"}],"fit_mode":"cover"}'
        $resp = Send-Job $base $video $audio $options
        $j = $null
        if ($resp.Status -eq 200) {
            try { $j = $resp.Body | ConvertFrom-Json } catch { $j = $null }
        }
        if ($j -and $j.job_id) {
            $jobId = $j.job_id
            Pass ("job $jobId — khoảng $($j.files) file, {0:N1} MB" -f ($j.est_bytes / 1MB))
        } else {
            Fail "HTTP $($resp.Status): $($resp.Body)"
        }
    } catch {
        Fail "không tạo được job: $($_.Exception.Message)"
    }
    if (-not $jobId) { throw "dừng: không tạo được job" }

    # ---- 8. đợi job xong --------------------------------------------------
    Head "8. Đợi job kết thúc (tối đa $TimeoutSec giây)"
    $final = $null
    $deadline = (Get-Date).AddSeconds($TimeoutSec)
    $lastProgress = -1
    while ((Get-Date) -lt $deadline) {
        $s = $null
        try { $s = (Get-Json "$base/api/jobs/$jobId").Body } catch { $s = $null }
        if ($s) {
            # `progress` của API là số thực 0–100 (không phải 0–1).
            if ([math]::Round($s.progress) -ne $lastProgress) {
                $lastProgress = [math]::Round($s.progress)
                Write-Host ("   {0,3}% — {1}" -f $lastProgress, $s.status)
            }
            if ($s.status -in @("done", "error", "cancelled")) {
                $final = $s
                break
            }
        }
        Start-Sleep -Seconds 1
    }
    if ($final -and $final.status -eq "done") {
        Pass "job $jobId xong (progress $($final.progress)), API vẫn trả lời /api/jobs/{id}"
    } else {
        $why = if ($final) { "trạng thái $($final.status), lỗi: $($final.error)" } else { "quá $TimeoutSec giây chưa xong" }
        Fail "job $jobId KHÔNG xong — $why"
    }

    # ---- 9. mp4 + ffprobe -------------------------------------------------
    Head "9. File mp4 trong kho của job + ffprobe"
    $jobDir = Join-Path (Join-Path $dataDir "library") $jobId
    $mp4 = @(Get-ChildItem -LiteralPath $jobDir -Filter *.mp4 -File -ErrorAction SilentlyContinue)
    if ($mp4.Count -ge 1 -and $mp4[0].Length -gt 0) {
        Pass "mp4 tồn tại: $($mp4[0].FullName) ($($mp4[0].Length) B)"
        $r = Invoke-Native $ffprobePath @("-v", "error", "-show_entries", "format=duration:stream=codec_type,codec_name",
                "-of", "default=nw=1", $mp4[0].FullName)
        if ($r.Code -eq 0 -and $r.Text -match "codec_type=video" -and $r.Text -match "codec_type=audio" -and
            $r.Text -match "duration=") {
            Pass "ffprobe đọc được: $($r.Text -replace "`n", ", ")"
        } else {
            Fail "ffprobe không đọc được mp4 (mã $($r.Code)): $($r.Text)"
        }
    } else {
        Fail "không thấy file mp4 trong thư mục kho của job: $jobDir"
    }
    $exitCode = 0
} catch {
    # Lỗi do script nêu ra đã có chữ "dừng:" ở đầu; lỗi bất ngờ thì in nguyên văn.
    Write-Host ""
    Write-Host "   $($_.Exception.Message)" -ForegroundColor Yellow
} finally {
    # ---- 10. tắt server --------------------------------------------------
    Head "10. Tắt server + dọn thư mục tạm"
    try {
        Stop-Server
        Pass "server đã tắt (không còn tiến trình nào do script khởi động)"
    } catch {
        Fail "không tắt được server: $($_.Exception.Message)"
    }
    if ($script:http) { $script:http.Dispose() }
    if ($script:work -and (Test-Path -LiteralPath $script:work)) {
        if ($Keep -or $exitCode -ne 0) {
            Write-Host "   (giữ thư mục làm việc: $script:work)"
        } else {
            Remove-Item -LiteralPath $script:work -Recurse -Force -ErrorAction SilentlyContinue
        }
    }
}

$failed = @($script:results | Where-Object { -not $_.ok })
Write-Host ""
Write-Host "=== win_smoke: $($script:results.Count - $failed.Count)/$($script:results.Count) bước PASS ==="
foreach ($f in $failed) { Write-Host "   [FAIL] $($f.msg)" -ForegroundColor Red }
if ($failed.Count -gt 0) { exit 1 }
exit 0
