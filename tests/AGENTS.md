# tests/

- wsc 連携テスト (`common/mod.rs`) は外部プロセス wsc にファイルパスを渡す必要があるため、`tempfile` で一時ファイルを作成することを例外として許可する（wsc 連携テストに限る。`#[ignore]` 付きで通常実行からは除外）。wsc が存在しない場合は成功扱いにせず panic で失敗させる
- wsc 連携テストの `#[ignore]` は `src_build/` の生成コードで付与している
