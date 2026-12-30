//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
//	装置		:	MuFTDR2R 時系列データ表示・解析（試験）
//	ファイル名	:	test_sample.cpp
//	目的		:	照合に使う、全部の型のチャンネルを持つデータを作る
//	作成		:	2026/12/29	渡辺　裕朗
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
#include "test_sample.h"

#include <algorithm>
#include <cmath>
#include <filesystem>
#include <limits>
#include <system_error>

#include "HsTestTmd.h"

namespace
{
	//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
	// [関数]	RowStart
	// [機能]	行の始まる位置を求める
	// [引数]	group	: グループ
	//			dTopHz	: 共通の時間軸の周波数
	//			nRow	: 行
	// [戻値]	位置
	// [備考]	行の数を決めるためだけに使う。計算に使う対応は CHsDataGroup が決める
	//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
	int64_t RowStart(const SampleGroup& group, double dTopHz, int64_t nRow)
	{
		const double	dHz		= HsSampleRateToHz(group.dRate, group.nType);
		const double	dOffset	= static_cast<double>(group.nOffset) * dTopHz / 1.0e9;
		return static_cast<int64_t>(std::floor(dOffset + static_cast<double>(nRow) * dTopHz / dHz + 0.5 + 1.0e-6));
	}

	//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
	// [関数]	SampleValue
	// [機能]	書く値を乱数から作る
	// [引数]	ch		: チャンネル
	//			dPos	: 行の位置。0 以上 1 未満
	//			r		: 乱数
	// [戻値]	値
	// [備考]	R32 は先頭の1割と中ほどが非数。中央値の、有効な値のない区間を通すため
	//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
	double SampleValue(const CHsScaleData& ch, double dPos, uint32_t r)
	{
		if (ch.IsBitData())
		{
			return r & 1;
		}
		const double	INF	= std::numeric_limits<double>::infinity();
		const double	NOT	= std::numeric_limits<double>::quiet_NaN();
		if (ch.GetDataType() == HS_TMD_TYPE_R32 && (dPos < 0.1 || (dPos > 0.3 && dPos < 0.6)))
		{
			return NOT;
		}
		if (ch.GetDataType() == HS_TMD_TYPE_R64 && r % 17 < 4)
		{
			const double	aSpecial[]	= { NOT, INF, -INF, -0.0 };
			return aSpecial[r % 17];
		}
		return static_cast<double>(r % 2000) - 1000.0 + static_cast<double>(r % 997) / 997.0;
	}
}

//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
// [関数]	MakeSample
// [機能]	全部の型のチャンネルを持つデータを作る
// [引数]	data	: 作る先
//			spec	: グループとステップ数
//			bDelay	: true:遅れのあるチャンネルを混ぜる
//			nShift	: チャンネルをグループに割り当てるときの、ずらし
//			strDir	: 一時ファイルを置くフォルダー(UTF-8)
// [戻値]	true:成功
// [備考]	チャンネルは MuFTDR2 の試験の HsTestMixed と同じ並び。単位(接点は組)ごとに、グループを順に割り当てる
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
bool MakeSample(CHsDataMF& data, const SampleSpec& spec, bool bDelay, int nShift, const std::string& strDir)
{
	const std::filesystem::path	dir	= std::u8string(strDir.begin(), strDir.end());
	std::error_code				error;
	std::filesystem::create_directories(dir, error);
	if (spec.aGroup.empty())
	{
		return HsTestMixed(data, dir, spec.nSteps, bDelay);
	}
	// チャンネルをグループに分ける=================================================================
	CHsDataMF	mixed;
	if (!HsTestMixed(mixed, dir, 1, bDelay))
	{
		return false;
	}
	CHsScaleDataArray	aCh;
	CHsIntArray			anGroup;
	const int			nGroups	= static_cast<int>(spec.aGroup.size());
	int					nUnit	= nShift;
	for (int i = 0; i < mixed.GetChannels(); ++nUnit)
	{
		for (int n = std::max(1, mixed.GetChannel(i).GetBitCount()); n > 0; --n, ++i)
		{
			aCh.Add(mixed.GetChannel(i));
			anGroup.Add(nUnit % nGroups);
		}
	}
	// 2番目のグループだけ遅れを大きくする。同じ時間軸のグループで、最大の遅れが違うようになる
	for (int i = 0; bDelay && i < static_cast<int>(aCh.GetSize()); ++i)
	{
		if (anGroup[i] == 1)
		{
			aCh[i].SetDelay(aCh[i].GetDelay() + 2.5f);
		}
	}
	CHsDWordArray		adwStep;
	CHsScaleDataArray	aOffset	= aCh;
	if (!CHsDataMF::MakeGroupOffsets(aOffset, anGroup, nGroups, adwStep))
	{
		return false;
	}
	// グループの表=================================================================================
	const auto	Hz	= [](const SampleGroup& g) { return HsSampleRateToHz(g.dRate, g.nType); };
	const SampleGroup&			top		= *std::max_element(spec.aGroup.begin(), spec.aGroup.end(),
		[&](const SampleGroup& a, const SampleGroup& b) { return Hz(a) < Hz(b); });
	CHsArray<HsDataGroupInput>	aInput;
	uint32_t					dwSeed	= 99;
	// 疎な表の欠測の行。実数は非数、ほかは -999 で、チャンネルの有効範囲によって中にも外にもなる
	std::vector<std::vector<uint8_t>>	aBlank(static_cast<size_t>(nGroups));
	for (int g = 0; g < nGroups; ++g)
	{
		aBlank[static_cast<size_t>(g)].resize(adwStep[g]);
	}
	for (int i = 0; i < static_cast<int>(aOffset.GetSize()); ++i)
	{
		aOffset[i].SetValue(aBlank[static_cast<size_t>(anGroup[i])].data(),
			aOffset[i].GetDataType() == HS_TMD_TYPE_R32 ? std::numeric_limits<double>::quiet_NaN() : -999.0);
	}
	if (!aInput.SetSize(nGroups))
	{
		return false;
	}
	for (int g = 0; g < nGroups; ++g)
	{
		// 共通の時間軸を覆うまで行を増やす
		const SampleGroup&	group	= spec.aGroup[static_cast<size_t>(g)];
		int64_t				nRows	= 1;
		while (RowStart(group, Hz(top), nRows) < spec.nSteps)
		{
			++nRows;
		}
		HsDataGroupInput&	input	= aInput[g];
		input.dSmpRate		= group.dRate;
		input.nRateType		= group.nType;
		input.nStartOffset	= group.nOffset;
		input.nRows			= nRows;
		if (!input.abData.SetSize(nRows * adwStep[g]))
		{
			return false;
		}
		for (int64_t r = 0; r < nRows; ++r)
		{
			// 欠測の塊。グループごとに違う並びにする
			if (spec.bSparse && (r / HS_SPARSE_ROWS * 7 + g * 3) % 5 < 2)
			{
				std::copy(aBlank[static_cast<size_t>(g)].begin(), aBlank[static_cast<size_t>(g)].end(),
					input.abData.GetData() + r * adwStep[g]);
				continue;
			}
			for (int i = 0; i < static_cast<int>(aOffset.GetSize()); ++i)
			{
				if (anGroup[i] == g)
				{
					dwSeed = dwSeed * 1664525u + 1013904223u;
					aOffset[i].SetValue(input.abData.GetData() + r * adwStep[g],
						SampleValue(aOffset[i], static_cast<double>(r) / static_cast<double>(nRows), dwSeed >> 8));
				}
			}
		}
	}
	// 共通の時間軸のヘッダー=======================================================================
	CHsDataMF	base;
	if (!HsTestLoadU16(base, dir, { HsTestInfo("A") }, { 0 })
		|| !base.ChangeSamplingRate(top.nType, static_cast<float>(top.dRate)))
	{
		return false;
	}
	HSS_TMD_HEADER	header	= base.GetFileHeader();
	header.fSmpRate		= static_cast<float>(top.dRate);
	header.cSmpRateType	= static_cast<int8_t>(top.nType);
	if (data.AssignGroups(header, aCh, anGroup, aInput, spec.nSteps) != EHsLoadResult::Ok)
	{
		return false;
	}
	for (int g = 0; spec.bSparse && g < nGroups; ++g)
	{
		if (!data.MakeSparse(g, aBlank[static_cast<size_t>(g)].data()))
		{
			return false;
		}
	}
	return data.IsSparse() == spec.bSparse;
}
