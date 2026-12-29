//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
//	装置		:	MuFTDR2R 時系列データ表示・解析（試験）
//	ファイル名	:	test_integ_case.cpp
//	目的		:	積算の照合の1ケースの実行。HS_ORIGINAL_CPP を定義すると、元のC++版を呼ぶ
//	作成		:	2026/12/27	渡辺　裕朗
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
#include "test_integ_case.h"

#include <chrono>

#include "core/HsIntegAnal.h"
#include "test_case_log.h"

#ifdef HS_ORIGINAL_CPP
#define RunIntegCase	RunIntegCaseCpp
#define TimeIntegCase	TimeIntegCaseCpp
#endif

namespace
{
	// 読み取り線の並び
	CHsInt64Array Positions(const IntegCase& c)
	{
		CHsInt64Array	aPos;
		for (int64_t n : c.anPos)
		{
			aPos.Add(n);
		}
		return aPos;
	}
}

//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
// [関数]	RunIntegCase
// [機能]	積算と進捗の通知を実行し、結果をすべて byte 列にする
// [引数]	data	: 対象のデータ
//			c		: 条件
//			eResult	: 計算の結果の出力先
// [戻値]	結果
// [備考]	なし
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
std::vector<uint8_t> RunIntegCase(const CHsDataMF& data, const IntegCase& c, EHsAnalResult& eResult)
{
	CaseLog			log;
	CaseProgress	progress(log, c.nCancel);
	CHsIntegResult	result;
	CHsString		strError;
	eResult	= HsCalcIntegrate(data, c.idc, Positions(c), c.bDelay, result, c.bProgress ? &progress : nullptr, &strError,
		c.nThreads);
	log.Add(eResult);
	for (int64_t i = 0; i < strError.GetLength(); ++i)
	{
		log.Add(strError.GetData()[i]);
	}
	// 積算値と、後処理の後の値---------------------------------------------------------------------
	log.Add(result.GetPositionCount());
	log.Add(result.GetItemCount());
	log.Add(result.GetStepCount());
	for (int nPos = 0; nPos < result.GetPositionCount(); ++nPos)
	{
		log.Add(result.GetStart(nPos));
		for (int nStep = 0; nStep < result.GetStepCount(); ++nStep)
		{
			for (int nItem = 0; nItem < result.GetItemCount(); ++nItem)
			{
				log.Add(result.GetSum(nPos, nStep, nItem));
				log.Add(result.GetValue(nPos, nStep, nItem));
			}
		}
	}
	// 区分の開始位置と、同時に取る統計-------------------------------------------------------------
	for (int64_t i = 0; i < result.GetStepStartCount(); ++i)
	{
		log.Add(result.GetStepStart(i));
		log.Add(result.GetStepType(i));
	}
	log.AddStat(result.GetStat());
	return log.aData;
}

//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
// [関数]	TimeIntegCase
// [機能]	1回の積算にかかる時間を計る
// [引数]	data	: 対象のデータ
//			c		: 条件
// [戻値]	時間 [秒]。失敗したら負
// [備考]	統計と式の計算も含む
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
double TimeIntegCase(const CHsDataMF& data, const IntegCase& c)
{
	const CHsInt64Array	aPos	= Positions(c);
	CHsIntegResult		result;
	const auto			start	= std::chrono::steady_clock::now();
	const EHsAnalResult	eResult	= HsCalcIntegrate(data, c.idc, aPos, c.bDelay, result, nullptr, nullptr, c.nThreads);
	const double		dSec	= std::chrono::duration<double>(std::chrono::steady_clock::now() - start).count();
	return eResult == EHsAnalResult::Ok ? dSec : -1.0;
}
