//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
//	装置		:	MuFTDR2R 時系列データ表示・解析（試験）
//	ファイル名	:	test_stat_case.cpp
//	目的		:	統計の照合の1ケースの実行。HS_ORIGINAL_CPP を定義すると、元のC++版を呼ぶ
//	作成		:	2026/12/26	渡辺　裕朗
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
#include "test_stat_case.h"

#include <chrono>

#include "core/HsStatAnal.h"
#include "test_case_log.h"

#ifdef HS_ORIGINAL_CPP
#define RunStatCase		RunStatCaseCpp
#define TimeStatCase	TimeStatCaseCpp
#endif

namespace
{
	// 区間の並びを記録する
	void AddSegments(CaseLog& log, bool bResult, const CHsStatSegmentArray& a)
	{
		log.Add(bResult);
		log.Add(a.GetSize());
		for (int64_t i = 0; i < a.GetSize(); ++i)
		{
			log.Add(a[i].nStart);
			log.Add(a[i].nRange);
		}
	}
}

//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
// [関数]	RunStatCase
// [機能]	区間の指定、統計、進捗の通知を実行し、結果をすべて byte 列にする
// [引数]	data	: 対象のデータ
//			c		: 条件
// [戻値]	結果
// [備考]	なし
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
std::vector<uint8_t> RunStatCase(const CHsDataMF& data, const StatCase& c)
{
	CaseLog			log;
	CaseProgress	progress(log, c.nCancel);
	IHsProgress*	pProgress	= c.bProgress ? &progress : nullptr;
	CHsInt64Array	aPos;
	for (int64_t n : c.anPos)
	{
		aPos.Add(n);
	}
	// 区間の並び-----------------------------------------------------------------------------------
	CHsStatSegmentArray	aSeg[4];
	AddSegments(log, HsStatFromLines(data, c.bDelay, aPos, c.nOffset, c.nRange, aSeg[0]), aSeg[0]);
	AddSegments(log, HsStatBetweenLines(data, c.bDelay, aPos, false, aSeg[1]), aSeg[1]);
	AddSegments(log, HsStatBetweenLines(data, c.bDelay, aPos, true, aSeg[2]), aSeg[2]);
	AddSegments(log, HsStatMulti(data, c.bDelay, c.multi, aPos, aSeg[3]), aSeg[3]);
	CHsInt64Array	aSplit;
	log.Add(HsStatSplitPositions(c.anPos[0], c.anPos[1], c.nRange, aSplit));
	for (int64_t i = 0; i < aSplit.GetSize(); ++i)
	{
		log.Add(aSplit[i]);
	}
	// 区間の並びごとの統計-------------------------------------------------------------------------
	for (const CHsStatSegmentArray& a : aSeg)
	{
		CHsStatResult	result;
		log.Add(HsCalcStat(data, a, c.bDelay, result, pProgress, c.nThreads));
		log.AddStat(result);
	}
	// 範囲外の位置も含む1区間。積算はこの形で呼ぶ。進捗の全体の量は、実際の点数と違うことがある----
	CHsStatResult	direct;
	int64_t			nDone	= 3;
	if (direct.Init(data, 2))
	{
		log.Add(direct.Calc(data, 1, HsStatSegment{ c.nDirect, c.nRange }, c.bDelay, pProgress, nDone, 1000, {}, c.nThreads));
		log.Add(nDone);
		log.AddStat(direct);
		log.Add(direct.Calc(data, 0, HsStatSegment{ 0, int64_t(1) << 40 }, c.bDelay, pProgress, nDone, 1000, {}, c.nThreads));
	}
	return log.aData;
}

//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
// [関数]	TimeStatCase
// [機能]	全チャンネルの、全範囲を同じ長さに分けた統計にかかる時間を計る
// [引数]	data		: 対象のデータ
//			nThreads	: スレッド数。0 は自動
//			nRange		: 1区間の点数
// [戻値]	時間 [秒]
// [備考]	なし
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
double TimeStatCase(const CHsDataMF& data, int nThreads, int64_t nRange)
{
	CHsStatSegmentArray	aSeg;
	CHsStatResult		result;
	for (int64_t i = 0; i + nRange <= data.GetSteps(); i += nRange)
	{
		HsStatAddSegment(data, true, i, i + nRange, aSeg);
	}
	const auto	start	= std::chrono::steady_clock::now();
	HsCalcStat(data, aSeg, true, result, nullptr, nThreads);
	return std::chrono::duration<double>(std::chrono::steady_clock::now() - start).count();
}
