package dev.vishare.app

/** Tham số PoC dùng chung P1/P2 (`docs/todos/p1-network-binding.md`, `p2-fd-pipeline.md`). */
object TestConfig {
    /** Port UDP (P1) / QUIC (P2) của test. */
    const val UDP_PORT = 45678

    /** Chờ peer tối đa 2 phút — người dùng phải thao tác trên máy kia. */
    const val ACCEPT_TIMEOUT_SEC = 120L
}
