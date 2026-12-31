# MuFTDR2R

時系列データの表示と解析のアプリケーション [MuFTDR2](https://github.com/hssr0111-lgtm/pub_MuFTDR2) の、計算部を Rust にした版。機能と操作、計算の結果は C++版と同じ。使い方は、C++版の `docs` を見る。

MuFTDR2（C++ / wxWidgets）のコアを、段階的に Rust へ移す。画面は C++ のまま使う。MuFTDR2 の版 0.4.0 に合わせてある。

## 構成

| 場所 | 内容 |
|---|---|
| `crates/hs_core` | 移植したデータ処理。`unsafe` は使わない |
| `crates/hs_ffi` | C++ から呼ぶための C ABI（静的ライブラリ）。宣言は `include/HsRust.h` |
| `cpp/UseRust.cmake` | MuFTDR2 のビルドに割り込み、移植済みのファイルを Rust版に差し替える |
| `cpp/HsDecimateRust.cpp`、`cpp/HsStatAnalRust.cpp`、`cpp/HsIntegAnalRust.cpp` | 差し替えるファイル。中身を Rust の呼び出しにしたもの |
| `cpp/Hs*Rust.inl` | 一部の関数だけを差し替えるコード。MuFTDR2 のソースから元の関数を切り取り、代わりに入れる |
| `cpp/HsRustData.h` | `CHsDataMF` の内容を Rust に渡す形にする。周波数の違うグループの表と、欠測の塊を省いた表にも対応する |
| `cpp/test_rust_compare.cpp`、`cpp/test_*_case.cpp` | 元のC++版とのビット単位の照合と、速さの比較 |
| `cpp/test_sample.cpp` | 照合に使う、全部の型とグループを持つデータと、欠測の塊を省いたデータを作る |
| `cpp/xvfb_run.sh` | Linux の画面の試験で、仮想の画面を起動する |

差し替え方は2通りある。ファイルの大部分を移すものは `cpp/*Rust.cpp` に置き換える。一部の関数だけを移すものは、構成のときに `build\<debug|release>\rust_src` にソースを作る。どちらも、差し替えるファイルや関数が MuFTDR2 になければ構成が止まる。

MuFTDR2 のファイルは変更しない。隣の、このフォルダーの名前から末尾の `R` を除いた名前のフォルダー（`MuFTDR2R` なら `..\MuFTDR2`、`pub_MuFTDR2R` なら `..\pub_MuFTDR2`）を参照する。別の場所なら、環境変数 `MUFTDR2_DIR` で指定する。

## ビルドと試験

Git Bash で実行する。ターゲットの名前は MuFTDR2 の `Makefile` と同じ。

```bash
make win-rel                             # Windows の Release版。出力は bin_win/MuFTDR2.exe
make linux-rel                           # Linux の Release版(WSL の中でビルドする)。出力は bin_linux/MuFTDR2
make test-win-rel                        # ビルドして全試験。ほかも名前の前に test- を付ける
make test-win-rel CTEST_ARGS='-E hs_ui'  # 画面の試験を除く
make dist                                # 配布する bin_win と bin_linux を作り、ライセンスを添える
```

- Debug版は `win-dbg` と `linux-dbg`。出力は `bin_win/debug` と `bin_linux/debug`。取込みのプラグインは、それぞれの下の `plugins` に出る。
- 中間ファイルと試験の一時ファイルは、Linux版も含めて、このフォルダーの `build` に置く。MuFTDR2 の `bin_win`、`bin_linux`、`build` には書かない。
- `make` は `winget install ezwinports.make` で入れる。
- Windows版は `build.bat [debug|release] [ctest の引数]` でもビルドと全試験ができる。
- `test-` は、MuFTDR2 のビルド、Rust の検査と試験、MuFTDR2 の全試験を続けて行う。
- 速さの比較は `build/<プリセット>/hs_rust_compare bench [ファイルの番号、TMDのファイル名、sample のどれか [項目名の一部]]`。`sample` は、周波数の違うグループを持つデータを作って計る。1スレッドと並列の両方を計る。
- Windows版のビルドには、`llvm-rc` のあるフォルダー（VS の `VC\Tools\Llvm\x64\bin` など）が `PATH` に要る。
- Rust は `rustup` で入れる。Linux版には、WSL の中にも要る。crate の外部依存はない。

`cargo` を直接使うときは、VSの開発者用プロンプトではなく通常のターミナルで実行する。開発者用プロンプトで Git の `link.exe` が `PATH` の先にあると、リンクに失敗する（`Makefile` と `build.bat` は対処済み）。

## 移植の状況

| 対象 | 状態 |
|---|---|
| `core/HsDecimate` | 済み |
| `core/HsStatAnal` | 済み。結果の入れ物 `CHsStatResult` と、進捗の通知と中止は C++ に残す |
| `core/HsIntegAnal` | 足し込みは済み。式の計算（`HsFuncParser`）、結果の入れ物、進捗の通知と中止は C++ に残す |
| `core/HsHist2D` | 数え上げは済み。定義ファイルの読み書きは C++ に残す |
| `core/HsAutoLine` | 検索は済み。条件ファイルの読み書きは C++ に残す |
| `lib/HsMeas/HsFilter` | 移動平均、中央値、微分、積分と、結果の書き込みは済み。FFT を使うフィルターは C++版の PocketFFT（`HsFftBand`）を使う。チャンネルの追加は C++ に残す |
| `lib/HsMeas/HsNifsq8` | 1ステップの圧縮と復号は済み。ヘッダー、終端符号、ファイルの読み書きは C++ に残す |
| `lib/HsMeas/HsDataEdit` | 周波数の変換は済み。ほかの編集は C++ に残す |

移すのは、結果が元のC++版とビット単位で同じで、時間が C++版の 1.05 倍以内のものだけにする。ただし積算は、0.3.3 で C++版が速くなり、今は C++版の約 1.7 倍の時間がかかる。FFT を使うフィルターは、非数になった値の符号だけは比べない（コンパイラーが選ぶ加算の順で決まるため）。非数になる位置と、ほかの値はすべて比べる。

照合（`hs_rust_compare`）は、全部の型、遅れ、有効範囲、範囲外の指定、途中の中止、いろいろなスレッド数、周波数の違うグループ、欠測の塊を省いた表を組み合わせて行う。

### 並列計算

スレッドの割り当て、進捗の通知、中止は C++ に残し、元のC++版と同じ分け方にする。Rust の関数は、書き込む領域が重ならなければ、複数のスレッドから同時に呼べる。C++ からは、スレッドごとに重ならない領域だけを渡す。

### 周波数の違うグループ

- 共通の時間軸でないグループのチャンネルは、C++版と同じく、グループの表の行（元の点）で計算する。
- 位置と行の対応は `hs_core` の `axis.rs` にある。C++版の `CHsDataGroup` と同じ式で、`HsrTimeAxis` で渡す。
- 周波数の変換は、C++版と同じく、共通の時間軸に引き伸ばしてから行う。引き伸ばす処理は C++ に残す。

### 欠測の塊を省いた表

- 表は C++版の `CHsDataGroup` と同じ。行を 4096 行ごとの塊に分け、持っている塊を順に詰めた後ろに、欠測の行の塊を1つ置く。
- 境界は `HsrData` の `pChunk`（塊ごとの最初の行）、`nChunks`、`nStored`（持っている行の数）。`nChunks` が 0 なら密な表。`pRaw` と `nRawSize` は、持っている行と欠測の塊。
- 塊の数と番号は、境界で呼び出しごとに1回調べ、合わなければ失敗を返す。行の番号を番地にするのは `data.rs` の `DataView` だけ。
- 間引きと統計は、C++版と同じく、欠測の行の値が数えないものなら塊を飛ばす。
- 書き込む表は密に限る。フィルターは、C++版と同じく、書き戻す先のグループを先に密にする。周波数の変換は、密にしてから行う。

### 元のC++版を使うところ

- ローパス、ハイパス、バンドパスは、元のC++版の計算をそのまま使う。0.3.2 で C++版が PocketFFT に替わり、前の FFT の移植は要らなくなったため外した。
- 中央値フィルターは、データに `-0.0` があるときだけ、0 になった点を元のC++版と同じ `std::sort` で求め直す。`-0.0` と `+0.0` の並ぶ順が標準ライブラリで変わり、結果の 0 の符号が決まるため。

## 問い合わせと変更の提案

- 不具合の報告は Issues へ。版、OS、操作の手順、出たメッセージを書いてください。
- 質問、要望、感想は Discussions へ。
- プルリクエストは受け付けていません。直したい所があれば、Issues か Discussions で知らせてください。フォークして改変することは、ライセンスの範囲で自由です。

## ライセンス

[MIT](LICENSE)。使っている第三者のソフトウェアは、MuFTDR2 の `THIRD_PARTY.txt` と、Rust の標準ライブラリ（MIT または Apache-2.0）。
