//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
//	装置		:	MuFTDR2R 時系列データ表示・解析（C++との境界）
//	ファイル名	:	HsDecimateRust.cpp
//	目的		:	HsDecimate を Rust で実行する。MuFTDR2 の core/HsDecimate.cpp の代わりにビルドする
//	作成		:	2026/12/26	渡辺　裕朗
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
#include "core/HsDecimate.h"

#include <cstddef>

#include "HsRustData.h"

static_assert(sizeof(HsPlotColumn) == 32 && offsetof(HsPlotColumn, nValid) == 24);

//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
// [関数]	HsDecimate
// [機能]	表示位置 [nStart, nEnd) を nColumns 列に等分し、列ごとの最小、最大、平均を求める
// [引数]	data		: 対象のデータ
//			nCh			: チャンネル番号
//			nStart		: 表示範囲の最初の位置
//			nEnd		: 表示範囲の最後の次の位置
//			nColumns	: 列の数
//			pOut		: 出力先(nColumns 個)
//			pLimit		: 表示制限。nullptr なら制限なし
//			bCorrect	: true:遅れの補正をする
//			bValidRange	: true:有効範囲の外の値を除く(表示制限を指定しないときだけ見る)
// [戻値]	true:成功、false:引数が不正(pOut は変えない)
// [備考]	範囲と列の数は Rust の側で確かめる。共通の時間軸でないグループのチャンネルは、元の点だけを数える
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
bool HsDecimate(const CHsDataMF& data, int nCh, int64_t nStart, int64_t nEnd, int nColumns, HsPlotColumn* pOut,
	const CHsDispLimit* pLimit, bool bCorrect, bool bValidRange)
{
	if (nCh < 0 || nCh >= data.GetChannels())
	{
		return false;
	}
	const HsrData		view		= HsRustData(data, nCh);
	const HsrChannel	channel		= HsRustChannel(data, nCh);
	// 表示制限。無効か、タグが見つからなければ制限なし---------------------------------------------
	const int			nLimitCh	= pLimit ? pLimit->FindChannel(data) : -1;
	HsrLimit			limit		= {};
	if (nLimitCh >= 0)
	{
		limit.data			= HsRustData(data, nLimitCh);
		limit.channel		= HsRustChannel(data, nLimitCh);
		limit.dThreshold	= pLimit->m_dThreshold;
		limit.nCond			= pLimit->m_nCond;
	}
	return hsr_decimate(&view, &channel, nStart, nEnd, nColumns, pOut, nLimitCh >= 0 ? &limit : nullptr, bCorrect, bValidRange) != 0;
}
