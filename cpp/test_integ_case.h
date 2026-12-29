#pragma once
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
//	装置		:	MuFTDR2R 時系列データ表示・解析（試験）
//	ファイル名	:	test_integ_case.h
//	目的		:	積算の照合の1ケース。同じソースを、Rust版用と元のC++版用に2回ビルドする
//	作成		:	2026/12/27	渡辺　裕朗
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
#include <cstdint>
#include <vector>

#include "lib/HsMeas/HsAnalResult.h"
#include "lib/HsMeas/HsDataMF.h"
#include "lib/HsMeas/HsIntegralData.h"

//---------------------------------------------------------------------------------------------------------------------
//	目的:	照合の条件
//---------------------------------------------------------------------------------------------------------------------
struct IntegCase
{
	bool					bDelay		= true;		// true:遅れの補正をする
	bool					bProgress	= false;	// true:進捗の通知を受ける
	int						nCancel		= -1;		// 中止する通知の番号。負は中止しない
	int						nThreads	= 1;		// スレッド数。0 は自動
	std::vector<int64_t>	anPos;					// 読み取り線
	CHsIntegralDataArray	idc;					// 積算の定義
};

// 積算と進捗の通知を実行し、結果をすべて byte 列にする。eResult には計算の結果を返す
std::vector<uint8_t>	RunIntegCase(const CHsDataMF& data, const IntegCase& c, EHsAnalResult& eResult);
// 1回の積算にかかる時間 [秒]。統計と式の計算も含む
double					TimeIntegCase(const CHsDataMF& data, const IntegCase& c);

// 元のC++版。関数とクラスの名前を変えてビルドしたもの
std::vector<uint8_t>	RunIntegCaseCpp(const CHsDataMF& data, const IntegCase& c, EHsAnalResult& eResult);
double					TimeIntegCaseCpp(const CHsDataMF& data, const IntegCase& c);
