#++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
#	装置		:	MuFTDR2R 時系列データ表示・解析（ビルド定義）
#	ファイル名	:	Makefile
#	目的		:	Git Bash から、Rust を組み込んだ Windows 版と Linux 版をビルド、試験する入口
#					ターゲットの名前は MuFTDR2 の Makefile と同じ。差し替えの内容は cpp/UseRust.cmake にある
#	作成		:	2026/12/28	渡辺　裕朗
#++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
JOBS		?= 8
WSL_DISTRO	?= Ubuntu
# C++版の場所。隣の、このフォルダーの名前から末尾の R を除いたフォルダー
MUFTDR2_DIR	?= ../$(patsubst %R,%,$(notdir $(CURDIR)))

WIN		:= win-rel win-dbg
LINUX	:= linux-rel linux-dbg
TESTS	:= $(addprefix test-,$(WIN) $(LINUX))

.PHONY: help dist $(WIN) $(LINUX) $(TESTS)
.DEFAULT_GOAL := help

help:
	@echo "make win-rel | win-dbg | linux-rel | linux-dbg    build"
	@echo "make test-win-rel (test-win-dbg, test-linux-rel, test-linux-dbg)    build and test"
	@echo "make dist    build both releases and add license files to bin_win and bin_linux"
	@echo "CTEST_ARGS='-E hs_ui'    options for ctest"

# 名前の後ろから、CMake のプリセットと、cargo のプロファイルを決める
win-rel   test-win-rel:		PRESET := release
win-dbg   test-win-dbg:		PRESET := debug
linux-rel test-linux-rel:	PRESET := linux-release
linux-dbg test-linux-dbg:	PRESET := linux-debug
win-rel test-win-rel linux-rel test-linux-rel:	CARGO_OPT := --release
# 実行ファイルの出力先(表示用)
win-rel   test-win-rel:		BIN := bin_win
win-dbg   test-win-dbg:		BIN := bin_win/debug
linux-rel test-linux-rel:	BIN := bin_linux
linux-dbg test-linux-dbg:	BIN := bin_linux/debug

# MuFTDR2 を、Rust に差し替えて構成し、ビルドする。中間ファイルはこのフォルダーの build に置く
define BUILD
	mkdir -p build/tmp
	$(RUN) cmake -S $(MUFTDR2_DIR) --preset $(PRESET) -B $(CURDIR)/build/$(PRESET) \
		-DCMAKE_PROJECT_MuFTDR2_INCLUDE=$(CURDIR)/cpp/UseRust.cmake
	$(RUN) cmake --build build/$(PRESET) -j $(JOBS)
endef

# Rust の検査と試験の後に、MuFTDR2 の全試験を行う
define TEST
	$(RUN) cargo fmt --all --check
	$(RUN) cargo clippy --quiet --locked --workspace --all-targets $(CARGO_OPT) $(CARGO_DIR) -- -D warnings
	$(RUN) cargo test --quiet --locked --workspace $(CARGO_OPT) $(CARGO_DIR)
	$(RUN) ctest --test-dir build/$(PRESET) --output-on-failure -j $(TEST_JOBS) $(CTEST_ARGS)
endef

ifeq ($(OS),Windows_NT)
# INCLUDE と LIB は VC98 を指していることがあり、VS の変数があると rustc が Git の link.exe を使うので、外して呼ぶ。
# Git Bash は大文字と小文字を区別するので、両方の名前を外す
RUN			= env -u INCLUDE -u LIB -u include -u lib -u VCINSTALLDIR -u VSINSTALLDIR -u VCToolsInstallDir \
	-u VSCMD_ARG_TGT_ARCH PATH="$$HOME/.cargo/bin:$$PATH" TEMP="$(CURDIR)/build/tmp" TMP="$(CURDIR)/build/tmp"
TEST_JOBS	:= 6

$(WIN):
	$(BUILD)
	@echo "=> $(BIN)/MuFTDR2.exe"

$(addprefix test-,$(WIN)): test-%: %
	$(TEST)

# 配布する bin_win と bin_linux を作る。ライセンスを添える
dist: win-rel linux-rel
	@for d in bin_win bin_linux; do cp LICENSE $$d/LICENSE.txt && cp $(MUFTDR2_DIR)/THIRD_PARTY.txt $$d/ && echo "=> $$d"; done

# WSL の中で、同じ Makefile の同じ名前を作る
$(LINUX) $(addprefix test-,$(LINUX)):
	wsl.exe -d $(WSL_DISTRO) -- make --no-print-directory $@ JOBS=$(JOBS) MUFTDR2_DIR="$(MUFTDR2_DIR)" \
		CTEST_ARGS="$(CTEST_ARGS)"
else
RUN			= env PATH="$$HOME/.cargo/bin:$$PATH" TMPDIR="$(CURDIR)/build/tmp"
TEST_JOBS	= $(JOBS)
# Windows 用の target と混ざらないように分ける。UseRust.cmake と同じ場所
CARGO_DIR	= --target-dir build/$(PRESET)/cargo

$(LINUX):
	$(BUILD)
	@echo "=> $(BIN)/MuFTDR2"

$(addprefix test-,$(LINUX)): test-%: %
	$(TEST)

$(WIN) $(addprefix test-,$(WIN)):
	@echo "$@ は Windows の Git Bash で実行する"; exit 1
endif
