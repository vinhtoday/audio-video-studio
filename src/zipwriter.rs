//! Zip writer tối giản (method "stored", không nén) để gói nhiều file mp4 output
//! của các preset thành 1 link tải — tránh thêm dependency chỉ vì việc này.
//!
//! Mp4 đã nén sẵn nên "stored" gần như không mất gì về kích thước. Định dạng
//! được viết theo APPNOTE.TXT: local file header + central directory + EOCD,
//! CRC32 chuẩn (polynomial 0xEDB88320).
//!
//! K3: `add_stream` nén TỪ ĐĨA theo từng khối 64 KiB (không dựng file trong
//! RAM — tải nhiều file lớn cũng chỉ tốn 64 KiB đệm), và hỗ trợ ZIP64 cho
//! entry ≥ 4 GiB hoặc zip vượt 4 GiB / 65535 entry. CRC được điền lại vào
//! header sau khi stream xong (writer cần `io::Seek`).

use std::io;

// ---------------------------------------------------------------------------
// CRC32
// ---------------------------------------------------------------------------

/// Bảng CRC32 dựng lúc đầu tiên (OnceLock để không tính lại mỗi lần zip).
fn crc_table() -> &'static [u32; 256] {
    static TABLE: std::sync::OnceLock<[u32; 256]> = std::sync::OnceLock::new();
    TABLE.get_or_init(|| {
        let mut table = [0u32; 256];
        for i in 0..256u32 {
            let mut c = i;
            for _ in 0..8 {
                c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
            }
            table[i as usize] = c;
        }
        table
    })
}

/// CRC32 stream (K3): cập nhật từng khối rồi `finish()` lấy kết quả —
/// `add_stream` không cần cả file trong RAM.
struct Crc32 {
    crc: u32,
}

impl Crc32 {
    fn new() -> Self {
        Self { crc: 0xFFFF_FFFF }
    }
    fn update(&mut self, data: &[u8]) {
        let table = crc_table();
        for &b in data {
            self.crc = table[((self.crc ^ b as u32) & 0xFF) as usize] ^ (self.crc >> 8);
        }
    }
    fn finish(&self) -> u32 {
        !self.crc
    }
}

/// Chỉ dùng trong test (prod stream CRC qua [`Crc32`]).
#[cfg(test)]
fn crc32(data: &[u8]) -> u32 {
    let mut c = Crc32::new();
    c.update(data);
    c.finish()
}

// ---------------------------------------------------------------------------
// Zip writer
// ---------------------------------------------------------------------------

#[derive(Debug)]
struct CentralEntry {
    name: Vec<u8>,
    crc: u32,
    /// u64 + ZIP64 khi cần (K3) — mp4 dài vài giờ có thể vượt 4 GiB.
    size: u64,
    offset: u64,
    /// Entry này đã ghi local header ZIP64 (kể cả khi ép để test).
    zip64: bool,
}

/// K3: cần ZIP64 khi kích thước entry hoặc offset vượt phạm vi u32 của zip32
/// (hằng số 0xFFFFFFFF là giá trị "vượt" chính thức của định dạng).
fn zip64_needed(size: u64, offset: u64) -> bool {
    size >= 0xFFFF_FFFF || offset >= 0xFFFF_FFFF
}

/// Writer zip stream: ghi lần lượt từng file rồi `finish()` để chốt.
/// K3: cần `io::Seek` để điền CRC vào header sau khi stream xong.
pub struct ZipWriter<W: io::Write + io::Seek> {
    out: W,
    entries: Vec<CentralEntry>,
    /// Số byte đã ghi tính từ đầu zip — offset của entry kế tiếp.
    written: u64,
}

impl<W: io::Write + io::Seek> ZipWriter<W> {
    pub fn new(out: W) -> Self {
        Self { out, entries: Vec::new(), written: 0 }
    }

    /// Thêm 1 file từ dữ liệu có sẵn (chỉ còn dùng trong test — đường nén
    /// thật luôn stream từ đĩa qua `add_stream`).
    #[cfg(test)]
    pub fn add_bytes(&mut self, name: &str, data: &[u8]) -> io::Result<()> {
        let mut r = io::Cursor::new(data);
        self.add_stream_inner(name, data.len() as u64, &mut r, false)
    }

    /// K3: thêm 1 file bằng cách STREAM từ đĩa (64 KiB/lần) — không bao giờ
    /// dựng cả file trong RAM. `size` là kích thước đã đo; nếu dữ liệu đọc
    /// được khác `size` → lỗi rõ ràng (file đổi giữa chừng).
    pub fn add_stream(&mut self, name: &str, size: u64, r: &mut dyn io::Read) -> io::Result<()> {
        self.add_stream_inner(name, size, r, false)
    }

    #[allow(clippy::too_many_arguments)]
    fn add_stream_inner(
        &mut self,
        name: &str,
        size: u64,
        r: &mut dyn io::Read,
        force_zip64: bool,
    ) -> io::Result<()> {
        let name_bytes = name.as_bytes().to_vec();
        if name_bytes.len() > u16::MAX as usize {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Tên file trong zip quá dài.",
            ));
        }
        let offset = self.written;
        let zip64 = force_zip64 || zip64_needed(size, offset);
        // ZIP64 extra của local header: id 0x0001 + kích thước dữ liệu 16 +
        // uncompressed 8 byte + compressed 8 byte.
        let local_extra_len: u16 = if zip64 { 20 } else { 0 };

        // ---- Local file header (CRC điền lại sau khi stream xong) ----
        let mut hdr = Vec::with_capacity(30);
        put_u32(&mut hdr, 0x0403_4B50); // signature
        put_u16(&mut hdr, if zip64 { 45 } else { 20 }); // version needed
        put_u16(&mut hdr, 0x0800); // flags: UTF-8 tên file
        put_u16(&mut hdr, 0); // method: stored
        put_u16(&mut hdr, 0); // mod time
        put_u16(&mut hdr, 0x5A21); // mod date (1996-01-01, mtime 0)
        put_u32(&mut hdr, 0); // crc — điền lại sau
        put_u32(&mut hdr, if zip64 { 0xFFFF_FFFF } else { size as u32 }); // compressed
        put_u32(&mut hdr, if zip64 { 0xFFFF_FFFF } else { size as u32 }); // uncompressed
        put_u16(&mut hdr, name_bytes.len() as u16);
        put_u16(&mut hdr, local_extra_len);
        self.out.write_all(&hdr)?;
        self.out.write_all(&name_bytes)?;
        if zip64 {
            let mut ex = Vec::with_capacity(20);
            put_u16(&mut ex, 0x0001);
            put_u16(&mut ex, 16);
            put_u64(&mut ex, size);
            put_u64(&mut ex, size);
            self.out.write_all(&ex)?;
        }
        let header_len = (30 + name_bytes.len() + local_extra_len as usize) as u64;

        // ---- Stream dữ liệu + CRC từng khối ----
        let mut crc = Crc32::new();
        let mut buf = vec![0u8; 64 * 1024];
        let mut streamed: u64 = 0;
        loop {
            let n = r.read(&mut buf)?;
            if n == 0 {
                break;
            }
            crc.update(&buf[..n]);
            self.out.write_all(&buf[..n])?;
            streamed += n as u64;
        }
        if streamed != size {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("Entry \"{name}\" đổi kích thước khi nén (khai báo {size}, đọc {streamed})."),
            ));
        }

        self.entries.push(CentralEntry { name: name_bytes, crc: crc.finish(), size, offset, zip64 });
        self.written += header_len + streamed;

        // ---- Điền CRC thật vào header (header giữ nguyên độ dài) ----
        self.out.flush()?;
        self.out.seek(io::SeekFrom::Start(offset + 14))?;
        self.out.write_all(&crc.finish().to_le_bytes())?;
        self.out.seek(io::SeekFrom::Start(self.written))?;
        Ok(())
    }

    /// Chốt zip: central directory (+ ZIP64 EOCD khi cần) + EOCD. Trả về
    /// writer bên trong.
    pub fn finish(mut self) -> io::Result<W> {
        let dir_offset = self.written;
        let mut dir_size: u64 = 0;
        // K3: ZIP64 EOCD khi có entry zip64, quá 65535 entry, hoặc central
        // directory vượt vị trí / kích thước u32.
        let any_zip64 = self.entries.iter().any(|e| e.zip64)
            || self.entries.len() >= 0xFFFF
            || dir_offset >= 0xFFFF_FFFF;

        for e in &self.entries {
            let e64 = e.zip64;
            let extra_len: u16 = if e64 { 28 } else { 0 };
            let mut c = Vec::with_capacity(46);
            put_u32(&mut c, 0x0201_4B50); // signature
            put_u16(&mut c, if e64 { 45 } else { 20 }); // version made by
            put_u16(&mut c, if e64 { 45 } else { 20 }); // version needed
            put_u16(&mut c, 0x0800); // flags: UTF-8
            put_u16(&mut c, 0); // method
            put_u16(&mut c, 0); // mod time
            put_u16(&mut c, 0x5A21); // mod date
            put_u32(&mut c, e.crc);
            put_u32(&mut c, if e64 { 0xFFFF_FFFF } else { e.size as u32 });
            put_u32(&mut c, if e64 { 0xFFFF_FFFF } else { e.size as u32 });
            put_u16(&mut c, e.name.len() as u16);
            put_u16(&mut c, extra_len);
            put_u16(&mut c, 0); // comment
            put_u16(&mut c, 0); // disk number
            put_u16(&mut c, 0); // internal attrs
            put_u32(&mut c, 0); // external attrs
            put_u32(&mut c, if e64 { 0xFFFF_FFFF } else { e.offset as u32 });
            debug_assert_eq!(c.len(), 46);
            self.out.write_all(&c)?;
            self.out.write_all(&e.name)?;
            if e64 {
                // ZIP64 extra của central: uncompressed + compressed + offset
                // (mỗi trường 8 byte, không cần disk start).
                let mut ex = Vec::with_capacity(28);
                put_u16(&mut ex, 0x0001);
                put_u16(&mut ex, 24);
                put_u64(&mut ex, e.size);
                put_u64(&mut ex, e.size);
                put_u64(&mut ex, e.offset);
                self.out.write_all(&ex)?;
            }
            dir_size += 46 + e.name.len() as u64 + extra_len as u64;
        }

        let zip64_eocd_offset = self.written + dir_size;
        if any_zip64 {
            // [ZIP64 end of central directory record]
            let mut z = Vec::with_capacity(56);
            put_u32(&mut z, 0x0606_4B50);
            put_u64(&mut z, 44); // size of record trừ 12 byte đầu
            put_u16(&mut z, 45); // version made by
            put_u16(&mut z, 45); // version needed
            put_u32(&mut z, 0); // disk
            put_u32(&mut z, 0); // disk với central dir
            put_u64(&mut z, self.entries.len() as u64);
            put_u64(&mut z, self.entries.len() as u64);
            put_u64(&mut z, dir_size);
            put_u64(&mut z, dir_offset);
            self.out.write_all(&z)?;
            // [ZIP64 EOCD locator]
            let mut l = Vec::with_capacity(20);
            put_u32(&mut l, 0x0706_4B50);
            put_u32(&mut l, 0); // disk với zip64 EOCD
            put_u64(&mut l, zip64_eocd_offset);
            put_u32(&mut l, 1); // tổng số đĩa
            self.out.write_all(&l)?;
        }

        let mut eocd = Vec::with_capacity(22);
        put_u32(&mut eocd, 0x0605_4B50);
        put_u16(&mut eocd, 0); // disk
        put_u16(&mut eocd, 0); // disk với central dir
        put_u16(&mut eocd, if self.entries.len() >= 0xFFFF { 0xFFFF } else { self.entries.len() as u16 });
        put_u16(&mut eocd, if self.entries.len() >= 0xFFFF { 0xFFFF } else { self.entries.len() as u16 });
        put_u32(&mut eocd, if dir_size >= 0xFFFF_FFFF { 0xFFFF_FFFF } else { dir_size as u32 });
        put_u32(&mut eocd, if dir_offset >= 0xFFFF_FFFF { 0xFFFF_FFFF } else { dir_offset as u32 });
        put_u16(&mut eocd, 0); // comment length
        self.out.write_all(&eocd)?;

        self.out.flush()?;
        Ok(self.out)
    }
}

/// Chỉ dùng trong test: buộc entry dùng ZIP64 để kiểm đường ghi ZIP64 mà
/// không phải tạo file 4 GiB thật.
#[cfg(test)]
impl<W: io::Write + io::Seek> ZipWriter<W> {
    pub(crate) fn add_stream_forced_zip64(
        &mut self,
        name: &str,
        size: u64,
        r: &mut dyn io::Read,
    ) -> io::Result<()> {
        self.add_stream_inner(name, size, r, true)
    }
}

fn put_u16(buf: &mut Vec<u8>, v: u16) {
    buf.extend_from_slice(&v.to_le_bytes());
}
fn put_u32(buf: &mut Vec<u8>, v: u32) {
    buf.extend_from_slice(&v.to_le_bytes());
}
fn put_u64(buf: &mut Vec<u8>, v: u64) {
    buf.extend_from_slice(&v.to_le_bytes());
}

// ---------------------------------------------------------------------------
// Unit tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    /// CRC32 chuẩn của chuỗi rỗng và "123456789" (giá trị kiểm định từ spec).
    #[test]
    fn crc32_known_vectors() {
        assert_eq!(crc32(b""), 0x0000_0000);
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        let mut s = Crc32::new();
        s.update(b"1234");
        s.update(b"56789");
        assert_eq!(s.finish(), 0xCBF4_3926, "crc theo từng khối phải ra cùng kết quả");
    }

    #[test]
    fn zip_magic_and_eocd_present() {
        let mut w = ZipWriter::new(std::io::Cursor::new(Vec::new()));
        w.add_bytes("a.txt", b"hello").unwrap();
        w.add_bytes("dir/b.bin", &[0u8, 1, 2, 255]).unwrap();
        let out = w.finish().unwrap().into_inner();

        // Local header magic.
        assert_eq!(&out[0..4], &[0x50, 0x4B, 0x03, 0x04]);
        // EOCD ở cuối 22 bytes; "total entries" nằm ở byte 8–10 của EOCD.
        let n = out.len();
        assert_eq!(&out[n - 22..n - 18], &[0x50, 0x4B, 0x05, 0x06]);
        assert_eq!(u16::from_le_bytes([out[n - 14], out[n - 13]]), 2);
        // Nội dung nằm ở đúng vị trí trong stream.
        let a_pos = out.windows(5).position(|w| w == b"a.txt").unwrap();
        assert_eq!(&out[a_pos + 5..a_pos + 10], b"hello");
    }

    #[test]
    fn zip_two_files_offsets_consistent() {
        let mut w = ZipWriter::new(std::io::Cursor::new(Vec::new()));
        w.add_bytes("one.mp4", &[7u8; 100]).unwrap();
        w.add_bytes("two.mp4", &[9u8; 5]).unwrap();
        let out = w.finish().unwrap().into_inner();

        // Entry 2 offset trong central dir phải trỏ tới local header thứ hai.
        // Local 1: 30 + 7 + 100 = 137 bytes.
        // Central 2 bắt đầu sau central 1 (46 + 7) + EOCD không tính.
        let n = out.len();
        let central2 = n - 22 - (46 + 7); // central dir: 2 entries, entry2 ở cuối
        let off_bytes = &out[central2 + 42..central2 + 46];
        assert_eq!(u32::from_le_bytes(off_bytes.try_into().unwrap()), 137);
    }

    // ==== K3: stream từ đĩa + ZIP64 ==========================================

    #[test]
    fn zip64_can_xuat_tai_bien() {
        assert!(!zip64_needed(0, 0));
        assert!(!zip64_needed(0xFFFF_FFFE, 0));
        assert!(zip64_needed(0xFFFF_FFFF, 0), "size = 0xFFFFFFFF là cờ ZIP64");
        assert!(!zip64_needed(10, 0xFFFF_FFFE));
        assert!(zip64_needed(10, 0xFFFF_FFFF), "offset vượt u32 → ZIP64");
        assert!(zip64_needed(4 * 1024 * 1024 * 1024 + 1, 0), "> 4 GiB");
    }

    /// Đọc lại payload một entry từ local header (dùng chung cho test dưới):
    /// kích thước lấy từ chính header (entry ZIP64 khai báo size thật nên
    /// truyền vào qua `size`).
    fn read_entry(out: &[u8], offset: usize, size: usize) -> (String, Vec<u8>) {
        assert_eq!(&out[offset..offset + 4], &[0x50, 0x4B, 0x03, 0x04], "local header magic");
        let name_len = u16::from_le_bytes([out[offset + 26], out[offset + 27]]) as usize;
        let extra_len = u16::from_le_bytes([out[offset + 28], out[offset + 29]]) as usize;
        let name = String::from_utf8(out[offset + 30..offset + 30 + name_len].to_vec()).unwrap();
        let data_start = offset + 30 + name_len + extra_len;
        let crc = u32::from_le_bytes(out[offset + 14..offset + 18].try_into().unwrap());
        let data = out[data_start..data_start + size].to_vec();
        assert_eq!(crc32(&data), crc, "CRC trong header của {name}");
        (name, data)
    }

    #[test]
    fn stream_theo_khoi_khong_dung_ram() {
        let mut w = ZipWriter::new(std::io::Cursor::new(Vec::new()));
        // "File đĩa" 200 KiB đọc qua reader — payload phải nằm nguyên trong zip.
        let big: Vec<u8> = (0..200 * 1024).map(|i| (i % 251) as u8).collect();
        w.add_stream("big.bin", big.len() as u64, &mut io::Cursor::new(big.clone())).unwrap();
        w.add_bytes("small.txt", b"ok").unwrap();
        let out = w.finish().unwrap().into_inner();

        let (name, data) = read_entry(&out, 0, big.len());
        assert_eq!(name, "big.bin");
        assert_eq!(data, big, "stream phải ghi đủ từng byte");
        let (name2, data2) = read_entry(&out, 30 + 7 + big.len(), 2);
        assert_eq!((name2.as_str(), data2.as_slice()), ("small.txt", b"ok".as_slice()));
    }

    #[test]
    fn stream_sai_kich_thuoc_bi_tu_choi() {
        let mut w = ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let err = w
            .add_stream("doi.exe", 1000, &mut io::Cursor::new(vec![0u8; 10]))
            .unwrap_err();
        assert!(err.to_string().contains("đổi kích thước"), "{err}");
    }

    #[test]
    fn zip64_entry_va_eocd64() {
        let mut w = ZipWriter::new(std::io::Cursor::new(Vec::new()));
        w.add_bytes("a.mp4", &[1u8; 64]).unwrap();
        // Buộc ZIP64 cho entry nhỏ (test đường ghi) — như entry ≥ 4 GiB thật.
        w.add_stream_forced_zip64("lon.mp4", 32, &mut io::Cursor::new(vec![7u8; 32])).unwrap();
        let out = w.finish().unwrap().into_inner();
        let n = out.len();

        // EOCD thường vẫn ở cuối 22 byte, số entry giữ nguyên (2 < 0xFFFF).
        assert_eq!(&out[n - 22..n - 18], &[0x50, 0x4B, 0x05, 0x06]);
        assert_eq!(u16::from_le_bytes([out[n - 14], out[n - 13]]), 2);
        // Có [ZIP64 EOCD locator] (20 byte) + [ZIP64 EOCD record] ngay trước đó.
        let loc = &out[n - 22 - 20..n - 22];
        assert_eq!(&loc[0..4], &[0x50, 0x4B, 0x06, 0x07], "zip64 locator magic");
        let rec_off = u64::from_le_bytes(loc[8..16].try_into().unwrap()) as usize;
        assert_eq!(&out[rec_off..rec_off + 4], &[0x50, 0x4B, 0x06, 0x06], "zip64 EOCD magic");
        let total = u64::from_le_bytes(out[rec_off + 32..rec_off + 40].try_into().unwrap());
        assert_eq!(total, 2, "zip64 EOCD ghi đủ số entry");
        // Entry ZIP64: payload đọc lại nguyên vẹn qua đường ZIP64.
        let (name, data) = read_entry(&out, 30 + 5 + 64, 32);
        assert_eq!((name.as_str(), data.as_slice()), ("lon.mp4", vec![7u8; 32].as_slice()));
    }

    #[test]
    fn zip_sau_muoi_file() {
        // K3: tải nhiều file (≥ 60) — số entry, thứ tự và nội dung phải nguyên vẹn.
        let mut w = ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for i in 0..60 {
            w.add_bytes(&format!("phan_{i:02}.mp4"), vec![i as u8; 128].as_slice()).unwrap();
        }
        let out = w.finish().unwrap().into_inner();
        let n = out.len();
        assert_eq!(u16::from_le_bytes([out[n - 14], out[n - 13]]), 60);
        // Đọc lần lượt 60 local header.
        let mut pos = 0usize;
        let mut count = 0;
        while pos + 4 <= out.len() && out[pos..pos + 4] == [0x50, 0x4B, 0x03, 0x04] {
            let name_len = u16::from_le_bytes([out[pos + 26], out[pos + 27]]) as usize;
            let (name, data) = read_entry(&out, pos, 128);
            let i: usize = name.trim_start_matches("phan_").trim_end_matches(".mp4").parse().unwrap();
            assert_eq!(data, vec![i as u8; 128]);
            pos += 30 + name_len + 128;
            count += 1;
        }
        assert_eq!(count, 60, "phải có đúng 60 entry liên tiếp");
    }
}
