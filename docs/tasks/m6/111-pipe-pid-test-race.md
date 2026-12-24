# 111：修正管道測試對順序的假設

- 狀態：完成（commit 訊息開頭為「test(stub): 管道測試」）
- 危險區：否（只修改測試）
- 建議模型：Sonnet（DeepSeek 的服務沒有回應，2026-12-25 改派）
- 審查：Opus
- 依賴：094
- 相關：ADR-0015

## 背景

`pid_不符_accept_拒絕` 在 GitHub Actions 上失敗過一次。測試讓 `accept` 預期一個錯誤的 pid，`accept` 發現不符之後中斷連線並回傳 `PermissionDenied`。同一時間，另一端的 `connect` 開啟管道之後會查詢建立者的 pid。

- `connect` 先查詢時會成功，之後 `accept` 才中斷連線。
- `accept` 先中斷連線時，`connect` 查不到建立者的 pid，回傳 `PermissionDenied`。

兩種順序都符合 `connect` 和 `accept` 的規格。測試對 `connect` 的結果呼叫 `unwrap()`，只接受第一種順序。

## 要做什麼

修改 `crates/stub/src/elevated/tests.rs` 的 `pid_不符_accept_拒絕`，把整個函式換成以下內容。

```rust
#[test]
fn pid_不符_accept_拒絕() {
    let (name, t) = serve(pid() + 1, WAIT);
    // accept 可能在 connect 核對 pid 之前就中斷連線，這時 connect 也會被拒絕。
    let worker = connect(&name, pid());
    let err = t.join().unwrap().err().expect("應該被拒絕");
    assert_eq!(err.kind(), ErrorKind::PermissionDenied);
    if let Err(e) = worker {
        assert_eq!(e.kind(), ErrorKind::PermissionDenied);
    }
}
```

- `worker` 要保留到 `t.join()` 之後。提早關閉時，`accept` 可能因為其他原因失敗。
- `connect` 回傳其他種類的錯誤時，測試仍然要失敗。

## 要改的檔案

只有 `crates/stub/src/elevated/tests.rs`。不要修改 `pipe.rs` 和其他測試。

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked -p stub --lib -- elevated::tests --test-threads=1
```

完整的測試由 Opus 執行。

## 不要做的事

- 不要加入重試、等待或 `#[ignore]`。
- 不要執行安裝檔或解除安裝程式，不要使用 runas。
- 不要 commit，也不要推送。

## 結果

Opus 在 `connect` 核對 pid 之前暫時加入 100 毫秒的等待，讓 `accept` 一定先中斷連線。原本的測試失敗，錯誤碼與 GitHub Actions 上的相同，都是 `0x800700E9`。修改後的測試通過。確認之後已經移除這段等待。
