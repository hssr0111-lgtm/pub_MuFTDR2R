#pragma once
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
//	装置		:	MuFTDR2R 時系列データ表示・解析（試験）
//	ファイル名	:	test_lib_case.h
//	目的		:	2次元頻度、読み取り線の検索、フィルター、FFT、圧縮、周波数の変換の照合の1ケース。
//					同じソースを、Rust版用と元のC++版用に2回ビルドする
//	作成		:	2026/12/27	渡辺　裕朗
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
#include <cstdint>
#include <string>
#include <vector>

#include "core/HsAutoLine.h"
#include "core/HsHist2D.h"
#include "lib/HsMeas/HsDataMF.h"
#include "lib/HsMeas/HsFilter.h"

//---------------------------------------------------------------------------------------------------------------------
//	目的:	照合の内容
//---------------------------------------------------------------------------------------------------------------------
enum class ELibCase
{
	Hist,		// 2次元頻度
	Line,		// 読み取り線の検索
	Filter,		// フィルター
	Freq,		// 周波数の変換
	Fft,		// 実数FFT
	Encode,		// 圧縮。結果はファイルの内容
	Decode,		// 復号
	Count,
};

//---------------------------------------------------------------------------------------------------------------------
//	目的:	照合の条件。使う項目は内容ごとに違う
//---------------------------------------------------------------------------------------------------------------------
struct LibCase
{
	ELibCase				eCase		= ELibCase::Hist;	// 照合の内容
	bool					bProgress	= false;			// true:進捗の通知を受ける
	int						nCancel		= -1;				// 中止する通知の番号。負は中止しない
	int						nThreads	= 1;				// フィルターのスレッド数。0 は自動
	HsHist2DAxis			x, y;							// 2次元頻度の軸
	int64_t					nStart		= 0;				// 2次元頻度の開始、検索を始める位置
	int64_t					nEnd		= 0;				// 2次元頻度の終了
	CHsAutoLineCondArray	aCond;							// 検索の条件
	bool					bDelay		= true;				// 検索の遅れの補正
	std::vector<int64_t>	anLine;							// 検索の前からある線
	HsFilterParam			filter;							// フィルターの指定
	std::string				strTag;							// フィルターの結果のTAG
	float					fFreq		= 1.0f;				// 変換後の周波数 [Hz]
	std::vector<float>		afValue;						// FFT のデータ
	std::vector<uint16_t>	awWord;							// 圧縮する語
	int						nWords		= 1;				// 1ステップの語数
	std::string				strPath;						// 圧縮のファイル。復号では読むだけ
};

// 計算して、結果と進捗の通知をすべて byte 列にする。pSeconds には計算の時間 [秒] を返す
std::vector<uint8_t>	RunLibCase(const CHsDataMF& data, const LibCase& c, double* pSeconds = nullptr);
// 元のC++版。関数とクラスの名前を変えてビルドしたもの
std::vector<uint8_t>	RunLibCaseCpp(const CHsDataMF& data, const LibCase& c, double* pSeconds = nullptr);
