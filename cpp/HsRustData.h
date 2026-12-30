#pragma once
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
//	装置		:	MuFTDR2R 時系列データ表示・解析（C++との境界）
//	ファイル名	:	HsRustData.h
//	目的		:	CHsDataMF の内容を、Rust に渡す形にする
//	作成		:	2026/12/26	渡辺　裕朗
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
#include <algorithm>
#include <utility>

#include "HsRust.h"
#include "lib/HsMeas/HsDataMF.h"

// グループの行の時間軸
inline HsrTimeAxis HsRustTimeAxis(const CHsDataGroup& group)
{
	return { group.GetRatioNum(), group.GetRatioDen(), group.GetOffsetSteps(), group.m_nRows };
}

// out の表を、グループの表にする。疎な表なら、塊の表も渡す
inline void HsRustGroupTable(HsrData& out, const CHsDataGroup& group)
{
	out.pRaw		= group.m_abData.GetData();
	out.nRawSize	= group.m_abData.GetSize();
	out.nStepSize	= group.m_dwStepSize;
	out.pChunk		= group.IsSparse() ? group.m_anChunk.GetData() : nullptr;
	out.nChunks		= group.IsSparse() ? group.m_anChunk.GetSize() : 0;
	out.nStored		= group.m_nStored;
}

// 普通の表の参照。グループがないデータと、AssignGroupView の結果(行を1ステップとみなした表)に使う。
// data を変えるまで使える。ステップ数は GetSteps() と違って 0 で止めない。範囲外の位置の丸め方が、負の値で決まるため
inline HsrData HsRustTable(const CHsDataMF& data)
{
	// AssignGroupView の結果は表を持たないので、GetRawSize() は 0 になる
	const int64_t	nSize	= data.GetRawSize() > 0 ? data.GetRawSize() : data.GetAbsSteps() * data.GetStepSize();
	HsrData			out		= { data.GetRawData(), nSize, data.GetStepSize(), data.GetAbsSteps(),
		data.GetStepsUnclamped(), {}, nullptr, 0, 0 };
	if (const CHsDataGroup* pGroup = data.GetViewGroup())
	{
		HsRustGroupTable(out, *pGroup);
	}
	return out;
}

// チャンネルのある表の参照。グループがあればそのグループの表で、共通の時間軸の位置で読む。nCh は範囲内であること
inline HsrData HsRustData(const CHsDataMF& data, int nCh)
{
	HsrData	out	= HsRustTable(data);
	if (data.IsGrouped())
	{
		const CHsDataGroup&	group	= data.GetGroup(data.GetChannelGroup(nCh));
		HsRustGroupTable(out, group);
		if (!data.IsCommonAxisChannel(nCh))
		{
			out.axis	= HsRustTimeAxis(group);
		}
	}
	return out;
}

// チャンネルの情報。nCh は範囲内であること
inline HsrChannel HsRustChannel(const CHsDataMF& data, int nCh)
{
	const CHsScaleData&	channel	= data.GetChannel(nCh);
	HsrChannel			out		= {};
	out.nDataType		= channel.GetDataType();
	out.nBitIndex		= channel.GetOffsetInData();
	out.dwOffsetInStep	= channel.GetOffsetInStep();
	out.nDelaySteps		= data.GetDelaySteps(nCh);
	out.fMinLimit		= channel.GetMinLimit();
	out.fMaxLimit		= channel.GetMaxLimit();
	out.dScaleA			= channel.GetScaleA();
	out.dScaleB			= channel.GetScaleB();
	return out;
}
