# Bảo mật (Security Policy)

## Báo lỗi bảo mật

Vui lòng **không mở issue công khai** cho lỗ hổng bảo mật. Dùng **GitHub
Security Advisories** của repo này (tab **Security → Report a vulnerability**)
để báo cáo riêng tư; phản hồi trong vòng vài ngày.

## Phạm vi

Radio Video Studio là app **chạy local**: toàn bộ xử lý video/audio diễn ra trên
máy người dùng. Ngoại lệ duy nhất gửi dữ liệu ra ngoài là tính năng **phụ đề tự
động (ASR)** — gửi đoạn audio tới dịch vụ nhận dạng giọng nói online của z.ai;
tắt tính năng này nếu không muốn sử dụng (xem README, mục *Phụ đề tự động chạy
thế nào*).

## Quy tắc với thông tin xác thực (credentials)

- Không commit token, mật khẩu, khoá API vào code, issue hoặc lịch sử commit.
- Token GitHub cho việc đóng góp chỉ cần quyền tối thiểu (Contents / Workflows:
  *Read and write*), đặt hạn dùng ngắn và **revoke ngay khi hết việc**.
- Nếu token đã lộ (dán vào chat, commit nhầm…): revoke ngay trong GitHub →
  Settings → Developer settings, rồi xoá lịch sử chứa nó.
