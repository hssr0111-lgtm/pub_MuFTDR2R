#pragma once
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
//	装置		:	MuFTDR2R 時系列データ表示・解析（試験）
//	ファイル名	:	test_stat_case.h
//	目的		:	統計の照合の1ケース。同じソースを、Rust版用と元のC++版用に2回ビルドする
//	作成		:	2026/12/26	渡辺　裕朗
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
#include <cstdint>
#include <vector>

#include "lib/HsMeas/HsDataMF.h"
#include "lib/HsMeas/HsIntegralData.h"

//---------------------------------------------------------------------------------------------------------------------
//	目的:	照合の条件
//---------------------------------------------------------------------------------------------------------------------
struct StatCase
{
	bool				bDelay		= true;		// true:遅れの補正をする
	bool				bProgress	= false;	// true:進捗の通知を受ける
	int					nCancel		= -1;		// 中止する通知の番号。負は中止しない
	int					nThreads	= 1;		// スレッド数。0 は自動
	std::vector<int64_t>	anPos;				// 読み取り線
	int					nOffset		= 0;		// 線からのずれ
	int					nRange		= 0;		// 点数
	int64_t				nDirect		= 0;		// 直接 Calc に渡す開始位置。範囲外も渡す
	CHsCalcRangeInfo	multi;					// 複数区間
};

// 区間の指定、統計、進捗の通知を実行し、結果をすべて byte 列にする
std::vector<uint8_t>	RunStatCase(const CHsDataMF& data, const StatCase& c);
// 全範囲を nRange 点の区間に分けた統計にかかる時間 [秒]
double					TimeStatCase(const CHsDataMF& data, int nThreads, int64_t nRange);

// 元のC++版。関数とクラスの名前を変えてビルドしたもの
std::vector<uint8_t>	RunStatCaseCpp(const CHsDataMF& data, const StatCase& c);
double					TimeStatCaseCpp(const CHsDataMF& data, int nThreads, int64_t nRange);
