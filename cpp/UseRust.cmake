#++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
#	装置		:	MuFTDR2R 時系列データ表示・解析（ビルド定義）
#	ファイル名	:	cpp/UseRust.cmake
#	目的		:	MuFTDR2 のビルドに割り込み、移植済みの処理を Rust版に差し替える。MuFTDR2 のファイルは変えない
#	作成		:	2026/12/26	渡辺　裕朗
#++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
# 使い方: MuFTDR2 の構成で -DCMAKE_PROJECT_MuFTDR2_INCLUDE=<このファイル> を指定する(Makefile と build.bat が行う)
cmake_path(GET CMAKE_CURRENT_LIST_DIR PARENT_PATH HS_RUST_DIR)

# 実行ファイルとプラグインの出力先(HS_BIN_DIR)を、MuFTDR2 の中からこのフォルダーの同じ名前に替える。
# MuFTDR2 の CMakeLists.txt が決めた後、使われる前に替えるため、最初のサブフォルダーに入るところに割り込む
macro(add_subdirectory)
	if(CMAKE_CURRENT_SOURCE_DIR STREQUAL CMAKE_SOURCE_DIR)
		string(REPLACE "${CMAKE_SOURCE_DIR}/" "${HS_RUST_DIR}/" HS_BIN_DIR "${HS_BIN_DIR}")
	endif()
	_add_subdirectory(${ARGV})
endmacro()

# Linux の仮想の画面は、認証ファイルだけを /tmp に置いて起動する(MuFTDR2 の tests/CMakeLists.txt がこの変数を使う)
if(NOT WIN32)
	set(HS_XVFB_RUN ${HS_RUST_DIR}/cpp/xvfb_run.sh CACHE FILEPATH "仮想の画面を起動するプログラム")
endif()

# 元のソースから関数を切り取り、最後に切り取った場所に Rust を呼ぶコード(<名前>Rust.inl)を入れたソースを作る。
# 切り取る範囲は、[関数]の説明の罫線から、関数の閉じ括弧まで。関数が見つからなければ構成を止める
function(hs_patch_source source output)
	set_property(DIRECTORY ${CMAKE_SOURCE_DIR} APPEND PROPERTY CMAKE_CONFIGURE_DEPENDS ${source})
	cmake_path(GET source STEM name)
	file(READ ${source} text)
	string(REPLACE "\r\n" "\n" text "${text}")
	foreach(func IN LISTS ARGN)
		# 名前空間の中の関数は、1段下がっている
		set(indent "")
		string(FIND "${text}" "\n// [関数]\t${func}\n" at)
		if(at LESS 0)
			set(indent "\t")
			string(FIND "${text}" "\n\t// [関数]\t${func}\n" at)
		endif()
		if(at LESS 0)
			message(FATAL_ERROR "${source} に差し替える関数 ${func} が見つかりません。")
		endif()
		string(SUBSTRING "${text}" 0 ${at} before)
		string(FIND "${before}" "\n" top REVERSE)
		math(EXPR top "${top} + 1")
		string(SUBSTRING "${text}" 0 ${top} before)
		string(SUBSTRING "${text}" ${at} -1 after)
		string(FIND "${after}" "\n${indent}}\n" end)
		if(end LESS 0)
			message(FATAL_ERROR "${source} の関数 ${func} の終わりが見つかりません。")
		endif()
		string(LENGTH "\n${indent}}\n" length)
		math(EXPR end "${end} + ${length}")
		string(SUBSTRING "${after}" ${end} -1 after)
		set(text "${before}${after}")
	endforeach()
	# 切り取った関数の前方宣言も除く(FFT)
	foreach(func IN LISTS ARGN)
		string(REGEX REPLACE "\n\tvoid ${func}\\([^\n]*\\);" "" before "${before}")
	endforeach()
	set(text "#include \"HsRustData.h\"\n${before}#include \"${name}Rust.inl\"\n${after}")
	# 内容が同じなら書かない。書くと、毎回ビルドし直しになる
	set(old "")
	if(EXISTS ${output})
		file(READ ${output} old)
	endif()
	if(NOT old STREQUAL text)
		file(WRITE ${output} "${text}")
	endif()
endfunction()

# 差し替えの本体。MuFTDR2 の定義がすべて済んだ後に実行する
function(hs_use_rust)
	# 出力先がこのフォルダーの外なら、MuFTDR2 の実行ファイルを上書きするので、構成を止める
	get_property(plugins GLOBAL PROPERTY HS_IMPORT_PLUGINS)
	list(TRANSFORM plugins PREPEND hs_plugin_)
	foreach(target MuFTDR2 ${plugins})
		foreach(kind RUNTIME LIBRARY)
			get_target_property(dir ${target} ${kind}_OUTPUT_DIRECTORY)
			cmake_path(IS_PREFIX HS_RUST_DIR "${dir}" NORMALIZE inside)
			if(dir AND NOT inside)
				message(FATAL_ERROR "${target} の出力先 ${dir} が ${HS_RUST_DIR} の外にあります。")
			endif()
		endforeach()
	endforeach()

	# Rust の静的ライブラリ。変更の有無は cargo が調べるので、毎回呼ぶ
	find_program(HS_CARGO cargo HINTS "$ENV{USERPROFILE}/.cargo/bin" "$ENV{HOME}/.cargo/bin" REQUIRED)
	if(CMAKE_BUILD_TYPE STREQUAL "Debug")
		set(profile dev)
		set(folder debug)
	else()
		set(profile release)
		set(folder release)
	endif()
	# Linux の出力は、Windows の target と混ざらないように分ける。後ろは Rust の標準ライブラリが使うライブラリ
	if(WIN32)
		set(target_dir ${HS_RUST_DIR}/target)
		set(lib ${target_dir}/${folder}/hs_ffi.lib)
		set(system_libs kernel32 ntdll userenv ws2_32 dbghelp synchronization)
	else()
		set(target_dir ${CMAKE_BINARY_DIR}/cargo)
		set(lib ${target_dir}/${folder}/libhs_ffi.a)
		set(system_libs gcc_s util rt pthread m dl c)
	endif()
	add_custom_target(hs_rust_build
		COMMAND ${HS_CARGO} build --quiet --locked --package hs_ffi --profile ${profile}
			--target-dir ${target_dir}
		WORKING_DIRECTORY ${HS_RUST_DIR}
		BYPRODUCTS ${lib}
		VERBATIM
	)
	add_library(hs_rust STATIC IMPORTED GLOBAL)
	set_target_properties(hs_rust PROPERTIES IMPORTED_LOCATION ${lib})
	target_include_directories(hs_rust INTERFACE ${HS_RUST_DIR}/crates/hs_ffi/include)
	target_link_libraries(hs_rust INTERFACE ${system_libs})

	# hs_core のソースを、Rust を呼ぶものに替える。移植したファイルはここに加える
	set(names HsDecimate HsStatAnal HsIntegAnal)
	get_target_property(sources hs_core SOURCES)
	set(originals)
	foreach(name IN LISTS names)
		if(NOT "core/${name}.cpp" IN_LIST sources)
			message(FATAL_ERROR "hs_core に差し替える core/${name}.cpp が見つかりません。")
		endif()
		list(REMOVE_ITEM sources core/${name}.cpp)
		list(APPEND sources ${HS_RUST_DIR}/cpp/${name}Rust.cpp)
		list(APPEND originals ${CMAKE_SOURCE_DIR}/src/core/${name}.cpp)
	endforeach()
	set_target_properties(hs_core PROPERTIES SOURCES "${sources}")

	# 一部の関数だけを Rust に替えるソース。ターゲット、ファイル、切り取る関数
	set(HsHist2D hs_core core/HsHist2D HsCalcHist2D)
	set(HsAutoLine hs_core core/HsAutoLine SearchCross SearchBand)
	set(HsFilter hs_lib HsMeas/HsFilter Smooth SetDataFFT Frequency Calculus HsApplyFilter)
	set(HsFftSg hs_lib HsMath/HsFftSg FftBitrv2 FftCftfle4 FftCftble4 FftCftf1st FftCftb1st FftCftfmdl FftCftbmdl
		FftCftffix FftCftbfix FftCftfsub FftCftbsub FftRftfsub FftRftbsub FftRdft HsRealFFT)
	set(HsNifsq8 hs_lib HsMeas/HsNifsq8 Abs16 CHsNifsq8Decoder::Need CHsNifsq8Decoder::Dump
		CHsNifsq8Decoder::Get CHsNifsq8Decoder::DecodeStep BitLength CHsNifsq8Encoder::EncodeStep)
	set(HsDataEdit hs_lib HsMeas/HsDataEdit CHsDataEdit::ChangeFreq)
	foreach(name HsHist2D HsAutoLine HsFilter HsFftSg HsNifsq8 HsDataEdit)
		set(funcs ${${name}})
		list(POP_FRONT funcs target file)
		get_target_property(sources ${target} SOURCES)
		if(NOT "${file}.cpp" IN_LIST sources)
			message(FATAL_ERROR "${target} に差し替える ${file}.cpp が見つかりません。")
		endif()
		set(original ${CMAKE_SOURCE_DIR}/src/${file}.cpp)
		if(target STREQUAL "hs_lib")
			set(original ${CMAKE_SOURCE_DIR}/src/lib/${file}.cpp)
		endif()
		set(patched ${CMAKE_BINARY_DIR}/rust_src/${name}.cpp)
		hs_patch_source(${original} ${patched} ${funcs})
		list(REMOVE_ITEM sources ${file}.cpp)
		set_target_properties(${target} PROPERTIES SOURCES "${sources};${patched}")
		list(APPEND originals ${original})
	endforeach()
	# Linux では、短い点数の FFT に元のC++版も使う(理由は HsFftSgRust.inl)
	if(NOT WIN32)
		target_sources(hs_lib PRIVATE ${HS_RUST_DIR}/cpp/HsFftSgSmall.cpp)
	endif()
	foreach(target hs_lib hs_core)
		target_include_directories(${target} PRIVATE ${HS_RUST_DIR}/cpp)
		target_link_libraries(${target} PUBLIC hs_rust)
		add_dependencies(${target} hs_rust_build)
	endforeach()

	# 元のC++版との照合。関数とクラスの名前を変えてビルドし、1つのEXEに両方を入れる
	set(cases ${HS_RUST_DIR}/cpp/test_stat_case.cpp ${HS_RUST_DIR}/cpp/test_integ_case.cpp ${HS_RUST_DIR}/cpp/test_lib_case.cpp)
	add_library(hs_core_cpp OBJECT ${originals} ${cases})
	target_compile_definitions(hs_core_cpp PRIVATE HS_ORIGINAL_CPP)
	foreach(symbol HsDecimate HsStatLimit HsStatAddSegment HsStatFromLines HsStatBetweenLines HsStatSplitPositions HsStatMulti
			CHsStatResult HsCalcStat CHsIntegResult HsCalcIntegrate
			HsHist2DCalcBins HsHist2DCalcTick HsHist2DLoad HsHist2DSave CHsHist2DResult HsCalcHist2D
			HsResolveAutoLineTag HsAutoLineSearch HsAutoLineSearchMulti HsAutoLineSearchValue HsDeleteReadLinesAfter
			HsLoadAutoLineCond HsSaveAutoLineCond HsLoadAutoLineCondList HsSaveAutoLineCondList
			HsDefaultFilterTag HsFilterDeviceName HsApplyFilter HsRealFFT CHsNifsq8Decoder CHsNifsq8Encoder CHsDataEdit)
		target_compile_definitions(hs_core_cpp PRIVATE ${symbol}=${symbol}Cpp)
	endforeach()
	target_link_libraries(hs_core_cpp PRIVATE hs_lib)
	add_executable(hs_rust_compare ${HS_RUST_DIR}/cpp/test_rust_compare.cpp ${HS_RUST_DIR}/cpp/test_sample.cpp
		${cases})
	# データを作る HsTestTmd.h は MuFTDR2 の試験のものを使う
	target_include_directories(hs_rust_compare PRIVATE ${CMAKE_SOURCE_DIR}/tests)
	target_link_libraries(hs_rust_compare PRIVATE hs_core hs_core_cpp)
	target_compile_definitions(hs_rust_compare PRIVATE HS_SAMPLE_DIR="${HS_SAMPLE_DIR}"
		HS_WORK_DIR="${CMAKE_BINARY_DIR}")
	# 時間がかかるので、作ったデータを8つ、実ファイルを4つに分けて同時に動かす。Debug版では数分かかるので、先に始める
	foreach(part RANGE 0 7)
		add_test(NAME hs_rust_compare${part} COMMAND hs_rust_compare ${part} 8)
		set_tests_properties(hs_rust_compare${part} PROPERTIES COST 1000)
	endforeach()
	foreach(part RANGE 0 3)
		add_test(NAME hs_rust_compare_file${part} COMMAND hs_rust_compare file ${part})
		set_tests_properties(hs_rust_compare_file${part} PROPERTIES COST 1000)
	endforeach()
endfunction()

cmake_language(DEFER DIRECTORY ${CMAKE_SOURCE_DIR} CALL hs_use_rust)
