<div align="center">

<img src="assets/logo-256.png" width="96" alt="yub4-tify">

# yub4-tify

僕用の Spotify クライアント (Windows)。

**[⬇ ダウンロード](https://github.com/yub4-arema/yub4-tify/releases/latest)**

</div>

![ホーム](docs/images/home.webp)

| 再生中 | 歌詞 |
| --- | --- |
| ![再生中の画面](docs/images/stage.webp) | ![歌詞の画面](docs/images/lyrics.webp) |

画像の曲名とジャケットは架空のものです。

## 使い方

1. `yub4-tify-*-Setup.exe` を実行する (インストールしないなら `Portable.exe`)
2. 「Windows によって PC が保護されました」→「詳細情報」→「実行」
3. Spotify にログインする
4. 「デバイス」で「このパソコン」を選んで再生する

前の yub4-tify 0.1.0 が入っているときは、先に Windows の設定からアンインストールしてください。

## 見た目を変える

「設定」→「外観」で、明るさ、テーマ、レイアウトを選べます。自分で作るときは次を見てください。

- [テーマの作り方](docs/themes.md)
- [拡張機能の作り方](docs/extensions.md)
- [アプリの仕組み](docs/app.md)

## 開発

[Rust](https://rustup.rs) 1.90 以上が必要です。Windows では Visual Studio C++ Build Tools も入れてください。

```sh
git clone https://github.com/yub4-arema/yub4-tify.git
cd yub4-tify
cargo run --locked --release -p mystify
cargo test --locked --workspace
```

できあがるファイルは `target/release/yub4-tify.exe` です。

## もとにしたもの

[Mystify](https://github.com/Angelydapeely56/Mystify) をフォークして作っています。クレートの名前 (`mystify`) と拡張機能の API (`Mystify.*`) は、もとのままです。

## 注意とライセンス

- 非公式のアプリです。Spotify AB とは関係ありません。Spotify の名前とロゴは、それぞれの権利者のものです
- [MIT License](LICENSE)。次の同梱物は条件が別です
  - [PlayPlay resources](crates/mystify-core/src/playplay/data/NOTICE.md) (CC BY-NC-SA 4.0、非営利)
  - [Lyrics reading dictionaries](crates/mystify-core/src/readings/data/NOTICE.md)
  - [Google Cast sign-in](crates/mystify-core/src/cast/NOTICE.md) (MIT、Spotifast から)
  - [フォント](THIRD_PARTY_LICENSES.md)
