# Phase 0 — Setup & Workspace

> Todo chi tiết cho Phase 0. Kế hoạch tổng: [`../implementation-plan.md`](../implementation-plan.md) §2.
> Phase 0 = chạy PoC P1–P4 + dọn workspace. Todo PoC chi tiết: [`p1-network-binding.md`](p1-network-binding.md) · [`p2-fd-pipeline.md`](p2-fd-pipeline.md) · [`p3-sas-parity.md`](p3-sas-parity.md) · [`p4-survival.md`](p4-survival.md).

## A. PoC (bắt buộc trước mọi code sản phẩm)

- [x] P1 — P2P Network visibility + egress path → [`p1-network-binding.md`](p1-network-binding.md) — **đạt có điều kiện: unbound UDP echo qua P2P, bind-address/test3 không hoạt động**
- [ ] P2 — FD handover + build pipeline → [`p2-fd-pipeline.md`](p2-fd-pipeline.md) — **build pipeline pass arm64; FD handover vẫn cần app Android và test thiết bị**
- [ ] P3 — SAS parity → [`p3-sas-parity.md`](p3-sas-parity.md) — **bị chặn: phụ thuộc P2 và 2 máy Android**
- [ ] P4 — Screen-off / idle survival → [`p4-survival.md`](p4-survival.md) — **bị chặn: cần app Android và thiết bị thật**
- [x] Ghi "Kết luận PoC" vào từng file (mẫu có sẵn cuối mỗi file) — mỗi file ghi trạng thái chưa thực hiện, không suy diễn pass

## B. Dọn workspace

- [x] Tạo `crates/vishare-core` (rlib) với module `identity`, `pairing`, `transport`, `transfer`, `protocol` — đúng [`../architecture.md`](../architecture.md) §2.1
- [x] Tạo `crates/vishare-ffi` (cdylib) — UniFFI scaffolding rỗng (`uniffi::setup_scaffolding!()`)
- [x] Xóa 6 thư mục placeholder dư; workspace chỉ còn `vishare-core` và `vishare-ffi`
- [x] Root `Cargo.toml` → workspace (`members = ["crates/vishare-core", "crates/vishare-ffi"]`, `rust-version = "1.88"`)

## C. Ghim dependency

- [x] `vishare-core`: ghim đúng các phiên bản audit trong `Cargo.toml`
- [x] `vishare-ffi`: ghim `uniffi 0.32.2` (`cli` + `build`)
- [ ] Kotlin side (chuẩn bị cho P2/Phase 4): `net.java.dev.jna:jna:5.12.0@aar`, `kotlinx-coroutines-core ≥ 1.6`
- [x] Không thêm dependency ngoài [`../dependencies.md`](../dependencies.md) §2

## Done when

- [ ] P1–P4 có kết quả thiết bị; P1 đã fail, P2/P3/P4 chưa pass
- [x] `cargo test --workspace` chạy xanh trên desktop (skeleton)
- [x] `cargo ndk -t arm64-v8a build` ra được `.so` — NDK r29, `cargo-ndk 4.1.2`, `.so` arm64 đã đẩy lên OPPO PLD110/Android 16
- [ ] Kết luận P1 đã được ghi vào [`../android-networking.md`](../android-networking.md) §2.2/§5 — chờ test thiết bị
