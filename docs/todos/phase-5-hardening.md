# Phase 5 — Hardening & Security acceptance

> Todo chi tiết. Kế hoạch: [`../implementation-plan.md`](../implementation-plan.md) §2, §4 (test strategy).
> Tài liệu nền: [`../security.md`](../security.md) §4 (mitigations), §4.2 (S1–S6), §6 (residual risks).

## 1. Mô phỏng tấn công (S1–S6 — [`../security.md`](../security.md) §4.2)

- [ ] **S1 — giả cert của A:** endpoint giả cert, B kết nối → handshake fail ở verifier, UI cảnh báo MITM (không hiện fingerprint attacker)
- [ ] **S2 — MITM 2 session:** mục tiêu ban đầu là SAS lệch → user Không khớp → session hủy sạch; UI hiện không có bước chặn/xác nhận này, cần quyết định thiết kế trước khi acceptance có thể đạt
- [ ] **S3 — replay HELLO cũ:** phát lại HELO từ session trước → A đóng connection (sid/nonce/exp)
- [ ] **S4 — kết nối không QR:** biết IP A, kết nối → sai nonce → đóng, không lộ thông tin
- [ ] **S5 — resumption attempt:** client mang session state cũ → bị từ chối
- [ ] **S6 — metadata ác ý:** `../../x`, control chars, size sai → chặn ở Kotlin/Rust, không ghi ngoài thư mục đích

## 2. Robustness

- [ ] Fuzz nhẹ framing parser (postcard + length-prefix): input rác → luôn đóng connection đúng cách, không panic
- [ ] Timeout/cancel matrix: mọi tổ hợp (hủy ở từng state, timeout chồng chéo) → không treo, không leak
- [ ] Ngắt mạng giữa chừng (tắt Wi-Fi Direct, bật/tắt airplane) → UI báo đúng, state dọn sạch, retry được bằng QR mới
- [ ] Log audit: quét toàn bộ log call site — không key, cert DER, nonce, exporter, SAS ở mức INFO+ ([`../security.md`](../security.md) T8). Hiện `TransferRunner` log toàn bộ invitation (gồm nonce và có thể cả passphrase) và SAS; chưa đạt.
- [ ] Crash test: kill app giữa transfer → khởi động lại sạch, không file rác được đánh dấu hoàn tất

## 3. Device QA

- [ ] ≥ 2 hãng máy, OS: 1 máy ≤ Android 12, 1 máy ≥ Android 13 (tốt nhất thêm Android 14/15 cho FGS behavior)
- [ ] Chạy lại P1–P4 trên mỗi thiết bị release ([`../implementation-plan.md`](../implementation-plan.md) §4.3)
- [ ] Transfer matrix: file lớn/nhỏ, mạng yếu (ra xa AP), ngắt giữa chừng + resume

## 4. Release checklist

- [ ] Toàn bộ S1–S6 pass
- [ ] [`../security.md`](../security.md) §6 residual risks được xác nhận "đúng như công bố" — không có rủi ro mới phát sinh
- [ ] [`../dependencies.md`](../dependencies.md) §8: ghim phiên bản uniffi; chạy `cargo deny`/`cargo audit`
- [ ] Giới hạn out-of-scope ([`../security.md`](../security.md) §7) được nêu trong tài liệu phát hành / UI hướng dẫn (đặc biệt: **bắt buộc so SAS bằng mắt**)

## Done when

- [ ] Không mục nào fail; mọi fail đã có ghi nhận + quyết định (fix / chấp nhận + ghi residual risk)
