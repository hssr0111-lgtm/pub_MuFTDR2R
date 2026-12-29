//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
//	装置		:	MuFTDR2R 時系列データ表示・解析（C++との境界）
//	ファイル名	:	HsStatAnalRust.cpp
//	目的		:	統計演算と区間の指定を Rust で実行する。MuFTDR2 の core/HsStatAnal.cpp の代わりにビルドする。
//					結果の入れ物と、進捗の通知と中止は C++ で扱う
//	作成		:	2026/12/26	渡辺　裕朗
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
#include "core/HsStatAnal.h"

#include <algorithm>
#include <atomic>
#include <cstddef>
#include <utility>

#include "HsRustData.h"
#include "core/HsTableText.h"
#include "lib/base/HsParallel.h"

static_assert(sizeof(HsStatSegment) == 16 && offsetof(HsStatSegment, nRange) == 8);
static_assert(HS_STAT_AVG == 0 && HS_STAT_MIN == 1 && HS_STAT_MAX == 2 && HS_STAT_STDEV == 3 && HS_STAT_SUM == 4
	&& HS_STAT_SUM2 == 5 && HS_STAT_KINDS == 6 && HS_STAT_CONDS == 4);

namespace
{
	//-----------------------------------------------------------------------------------------------------------------
	//	目的:	大きさの上限
	//-----------------------------------------------------------------------------------------------------------------
	constexpr int64_t	MAX_CELLS		= 16 * 1024 * 1024;	// 区間数 × チャンネル数
	constexpr int64_t	MIN_RANGE_LIMIT	= 1 << 24;			// 1区間の点数の上限の下限値。これとデータ数の4倍の大きい方までを認める

	//-----------------------------------------------------------------------------------------------------------------
	//	目的:	複数のスレッドで計算するときの大きさ。元のC++版と同じ
	//-----------------------------------------------------------------------------------------------------------------
	constexpr int64_t	WORK_PER_THREAD	= 1 << 18;			// 1スレッドに持たせる値の数の下限
	constexpr int64_t	BATCH_BYTES		= 32 * 1024 * 1024;	// 中止を調べる間に処理するデータの大きさ [byte]

	// 1区間の点数の上限。旧版は範囲外の位置を最後の値として数えるので、終わらないほどの指定は断る
	int64_t RangeLimit(const CHsDataMF& data)
	{
		return std::max<int64_t>(MIN_RANGE_LIMIT, data.GetAbsSteps() * 4);
	}

	//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
	// [機能]	StatSourceクラスの宣言、Rust に渡す表とチャンネルの並び
	// [備考]	グループのないデータでは、表は1つ。グループがあれば、グループごとに表を持つ
	//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
	class StatSource
	{
	public:
		//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
		// [関数]	StatSource::Init
		// [機能]	全チャンネルの表と換算を並べる
		// [引数]	data		: 対象のデータ
		//			views		: 行の単位で計算するグループのデータ
		//			nChannels	: チャンネルの数。データより多ければ、GetData と同じく最後のチャンネルを読む
		// [戻値]	false:確保の失敗
		// [備考]	なし
		//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
		bool	Init(const CHsDataMF& data, const CHsGroupViews& views, int nChannels)
		{
			if (!m_aPart.SetSize(std::max(1, data.GetGroupCount())) || !m_aChannel.SetSize(nChannels)
				|| !m_anPart.SetSize(data.IsGrouped() ? nChannels : 0))
			{
				return false;
			}
			// チャンネルのないグループの表も、使わないが、正しい値にしておく
			for (int64_t g = 0; g < m_aPart.GetSize(); ++g)
			{
				m_aPart[g].data = HsRustData(data, 0);
			}
			const int	nLast	= data.GetChannels() - 1;
			for (int x = 0; x < nChannels; ++x)
			{
				const int			nCh		= std::min(x, nLast);
				const CHsDataMF*	pView	= views.Find(nCh);
				m_aChannel[x] = pView ? HsRustChannel(*pView, views.Column(nCh)) : HsRustChannel(data, nCh);
				if (!m_anPart.IsEmpty())
				{
					const int	g	= data.GetChannelGroup(nCh);
					m_anPart[x]	= g;
					// グループの最初のチャンネルで、表を決める
					if (x == 0 || views.Column(nCh) == 0)
					{
						m_aPart[g].data = pView ? HsRustTable(*pView) : HsRustData(data, nCh);
					}
				}
			}
			return true;
		}
		//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
		// [関数]	StatSource::SetRange
		// [機能]	集計する範囲を決める
		// [引数]	data	: Init と同じデータ
		//			nPos	: 最初の位置
		//			nSteps	: 点数
		// [戻値]	なし
		// [備考]	共通の時間軸でないグループでは、始まる位置が範囲に入る行(元の点)にする
		//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
		void	SetRange(const CHsDataMF& data, int64_t nPos, int64_t nSteps)
		{
			for (int g = 0; g < static_cast<int>(m_aPart.GetSize()); ++g)
			{
				const bool			bRows	= data.IsGrouped() && !data.GetGroup(g).IsCommon(data.GetAbsSteps());
				const CHsDataGroup*	pGroup	= bRows ? &data.GetGroup(g) : nullptr;
				m_aPart[g].nPos		= pGroup ? pGroup->RowFrom(nPos) : nPos;
				m_aPart[g].nSteps	= pGroup ? pGroup->RowFrom(nPos + nSteps) - m_aPart[g].nPos : nSteps;
			}
		}
		// チャンネル [nFrom, nTo) の範囲の値を加える。pValue と pCount は全チャンネルの先頭。false は引数の不正
		bool	Add(int64_t nFrom, int64_t nTo, bool bDelay, double* pValue, int64_t* pCount) const
		{
			return hsr_stat_add(m_aPart.GetData(), m_aPart.GetSize(), m_aChannel.GetData() + nFrom,
				m_anPart.IsEmpty() ? nullptr : m_anPart.GetData() + nFrom, bDelay, pValue + nFrom * HS_STAT_KINDS,
				pCount + nFrom, nTo - nFrom) != 0;
		}

	private:
		CHsArray<HsrStatPart>	m_aPart;		// 表と範囲
		CHsArray<HsrChannel>	m_aChannel;		// チャンネル
		CHsIntArray				m_anPart;		// チャンネルごとの表の番号。グループがなければ空
	};

	//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
	// [関数]	MakeSegments
	// [機能]	区間を作る関数を呼び、できた数に合わせて配列を縮める
	// [引数]	aSegment	: 出力先
	//			nMax		: 区間の数の最大
	//			func		: 出力先のポインターを受け取り、作った数を返す関数。負は失敗
	// [戻値]	true:区間がある、false:1つもないか、失敗
	// [備考]	なし
	//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
	template <class FUNC>
	bool MakeSegments(CHsStatSegmentArray& aSegment, int64_t nMax, FUNC func)
	{
		aSegment.RemoveAll();
		if (!aSegment.SetSize(nMax))
		{
			return false;
		}
		return aSegment.SetSize(std::max<int64_t>(func(aSegment.GetData()), 0)) && !aSegment.IsEmpty();
	}
}

//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
// [関数]	HsStatLimit
// [機能]	区間に使える点数を返す
// [引数]	data	: 対象のデータ
//			bDelay	: true:遅れの補正をする
// [戻値]	点数
// [備考]	なし
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
int64_t HsStatLimit(const CHsDataMF& data, bool bDelay)
{
	return bDelay ? data.GetSteps() : data.GetAbsSteps();
}

//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
// [関数]	HsStatAddSegment
// [機能]	0 <= nStart <= nEnd <= HsStatLimit のときだけ区間を足す
// [引数]	data		: 対象のデータ
//			bDelay		: true:遅れの補正をする
//			nStart		: 区間の開始位置
//			nEnd		: 区間の終了位置(含まない)
//			aSegment	: 追加先
// [戻値]	true:足した、false:範囲外か確保の失敗
// [備考]	なし
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
bool HsStatAddSegment(const CHsDataMF& data, bool bDelay, int64_t nStart, int64_t nEnd, CHsStatSegmentArray& aSegment)
{
	const int64_t	aPos[]	= { nStart, nEnd };
	HsStatSegment	aOut[2];
	return hsr_stat_between_lines(HsStatLimit(data, bDelay), aPos, 2, 0, aOut) == 1 && aSegment.Add(aOut[0]) >= 0;
}

//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
// [関数]	HsStatFromLines
// [機能]	読み取り線の位置 + nOffset から nRange 点の区間の並びを作る
// [引数]	data		: 対象のデータ
//			bDelay		: true:遅れの補正をする
//			aPos		: 読み取り線の位置
//			nOffset		: 線の位置から区間の開始までのずれ
//			nRange		: 区間の点数
//			aSegment	: 出力先
// [戻値]	true:区間がある、false:1つもない
// [備考]	なし
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
bool HsStatFromLines(const CHsDataMF& data, bool bDelay, const CHsInt64Array& aPos, int nOffset, int nRange,
	CHsStatSegmentArray& aSegment)
{
	return MakeSegments(aSegment, aPos.GetSize(), [&](HsStatSegment* pOut)
	{
		return hsr_stat_from_lines(HsStatLimit(data, bDelay), aPos.GetData(), aPos.GetSize(), nOffset, nRange, pOut);
	});
}

//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
// [関数]	HsStatBetweenLines
// [機能]	読み取り線の間の区間の並びを作る
// [引数]	data		: 対象のデータ
//			bDelay		: true:遅れの補正をする
//			aPos		: 読み取り線の位置
//			bAlternate	: true:1-2, 3-4, … の間だけ
//			aSegment	: 出力先
// [戻値]	true:区間がある、false:1つもない
// [備考]	なし
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
bool HsStatBetweenLines(const CHsDataMF& data, bool bDelay, const CHsInt64Array& aPos, bool bAlternate,
	CHsStatSegmentArray& aSegment)
{
	return MakeSegments(aSegment, aPos.GetSize(), [&](HsStatSegment* pOut)
	{
		return hsr_stat_between_lines(HsStatLimit(data, bDelay), aPos.GetData(), aPos.GetSize(), bAlternate, pOut);
	});
}

//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
// [関数]	HsStatSplitPositions
// [機能]	表示範囲を等間隔に区切る開始位置を作る
// [引数]	nDispStart	: 表示範囲の開始位置
//			nDispEnd	: 表示範囲の終了位置
//			nRange		: 区切る点数
//			aPos		: 開始位置の出力先
// [戻値]	true:成功、false:指定が正しくないか、1つもない
// [備考]	なし
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
bool HsStatSplitPositions(int64_t nDispStart, int64_t nDispEnd, int64_t nRange, CHsInt64Array& aPos)
{
	aPos.RemoveAll();
	const int64_t	nCount	= hsr_stat_split(nDispStart, nDispEnd, nRange, nullptr, 0);
	return nCount > 0 && aPos.SetSize(nCount)
		&& hsr_stat_split(nDispStart, nDispEnd, nRange, aPos.GetData(), nCount) == nCount;
}

//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
// [関数]	HsStatMulti
// [機能]	複数区間(.mcc)の区間の並びを作る
// [引数]	data		: 対象のデータ
//			bDelay		: true:遅れの補正をする
//			info		: ファイルから読んだままの条件
//			aPos		: 基準の位置
//			aSegment	: 出力先
// [戻値]	true:区間がある、false:区分がない、多すぎる、または1つもない
// [備考]	なし
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
bool HsStatMulti(const CHsDataMF& data, bool bDelay, const CHsCalcRangeInfo& info, const CHsInt64Array& aPos,
	CHsStatSegmentArray& aSegment)
{
	aSegment.RemoveAll();
	const int	nCount	= info.GetMultiCount();
	if (!info.IsMulti() || nCount < 1 || aPos.GetSize() > MAX_CELLS / nCount)
	{
		return false;
	}
	// データ番号への換算は写しに対してする。[0] は全体、[1] からが区分
	CHsCalcRangeInfo	work	= info;
	work.SetPos(data.GetSmpRateHz());
	return MakeSegments(aSegment, aPos.GetSize() * nCount, [&](HsStatSegment* pOut)
	{
		return hsr_stat_multi(HsStatLimit(data, bDelay), aPos.GetData(), aPos.GetSize(), work.m_naDelay[0],
			work.m_naDelay.GetData() + 1, work.m_naRange.GetData() + 1, nCount, pOut);
	});
}

//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
// [関数]	CHsStatResult::FindColumn
// [機能]	今のチャンネル番号の列を探す
// [引数]	nCh	: 今のチャンネル番号
// [戻値]	列の番号。計算した後に増えたチャンネルなどは -1
// [備考]	なし
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
int CHsStatResult::FindColumn(int nCh) const
{
	for (int i = 0; i < static_cast<int>(m_anChannelNo.GetSize()); ++i)
	{
		if (m_anChannelNo[i] == nCh)
		{
			return i;
		}
	}
	return -1;
}

//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
// [関数]	CHsStatResult::ShiftChannels
// [機能]	データにチャンネルが挿入されたときに、列が指すチャンネル番号をずらす
// [引数]	nAt		: 挿入した位置
//			nCount	: 挿入した本数
// [戻値]	なし
// [備考]	なし
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
void CHsStatResult::ShiftChannels(int nAt, int nCount)
{
	for (int64_t i = 0; i < m_anChannelNo.GetSize(); ++i)
	{
		if (m_anChannelNo[i] >= nAt)
		{
			m_anChannelNo[i] += nCount;
		}
	}
}

//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
// [関数]	CHsStatResult::Init
// [機能]	チャンネルの情報を写し、値を 0 にする
// [引数]	data		: 対象のデータ
//			nSegments	: 区間の数
// [戻値]	true:成功、false:大きすぎる指定か、確保の失敗
// [備考]	なし
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
bool CHsStatResult::Init(const CHsDataMF& data, int64_t nSegments)
{
	const int	nChannels	= data.GetChannels();
	if (nSegments < 0 || nChannels <= 0 || nSegments > MAX_CELLS / nChannels)
	{
		return false;
	}
	m_nSegments = 0;
	m_adValue.RemoveAll();
	m_adCond.RemoveAll();
	m_aChannel.RemoveAll();
	m_anChannelNo.RemoveAll();
	if (!m_adValue.SetSize(nSegments * nChannels * HS_STAT_KINDS) || !m_adCond.SetSize(nSegments * HS_STAT_CONDS))
	{
		return false;
	}
	for (int i = 0; i < nChannels; ++i)
	{
		if (m_aChannel.Add(data.GetChannel(i)) < 0 || m_anChannelNo.Add(i) < 0)
		{
			return false;
		}
	}
	m_strRateUnit	= HsSampleRateUnit(data);
	m_dTimeStep		= HsTimeStep(data);
	m_nSegments		= nSegments;
	return true;
}

//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
// [関数]	CHsStatResult::Calc
// [機能]	1区間を計算して、nSegment 番目に入れる(旧 CalcAverage)
// [引数]	data		: 対象のデータ
//			nSegment	: 結果を入れる区間の番号
//			segment		: 計算する区間
//			bDelay		: true:遅れの補正をする
//			pProgress	: 進捗の通知先。nullptr なら通知しない
//			nDone		: 進捗の通算の入出力
//			nTotal		: 進捗の全体の量
//			stage		: 段に分けた進捗の位置
//			nThreads	: スレッド数。0 は自動
// [戻値]	計算の結果
// [備考]	集計のほかは元のC++版と同じ。チャンネルの組ごとに分けて並列にし、進捗を通知する位置で区切って Rust を呼ぶ。
//			区切り方で結果は変わらない
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
EHsAnalResult CHsStatResult::Calc(const CHsDataMF& data, int64_t nSegment, const HsStatSegment& segment, bool bDelay,
	IHsProgress* pProgress, int64_t& nDone, int64_t nTotal, HsProgressStage stage, int nThreads,
	const CHsGroupViews* pViews)
{
	// 条件チェック=================================================================================
	const int		nChannels	= GetChannelCount();
	const int64_t	nRange		= std::max<int64_t>(segment.nRange, 0);
	// 旧版は範囲外の位置を最後の値として数える。終わらないほどの指定は断る
	if (nRange > RangeLimit(data))
	{
		return EHsAnalResult::BadArgument;
	}
	// 位置が大きすぎても、足し算があふれないようにする。データの終わりより先は、どこも最後の値になるので結果は変わらない
	const int64_t	nPos		= std::min(segment.nStart, INT64_MAX - nRange);

	// 呼び出し側が持たなければ、ここで作る
	CHsGroupViews	views;
	if (!pViews)
	{
		if (!views.Init(data))
		{
			return EHsAnalResult::NoMemory;
		}
		pViews = &views;
	}

	// 条件列と値の初期化===========================================================================
	CHsInt64Array	anCount;
	StatSource		source;
	if (!anCount.SetSize(nChannels) || !source.Init(data, *pViews, nChannels))
	{
		return EHsAnalResult::NoMemory;
	}
	double*		pValue	= m_adValue.GetData() + nSegment * nChannels * HS_STAT_KINDS;
	double*		pCond	= m_adCond.GetData() + nSegment * HS_STAT_CONDS;
	int64_t*	pCount	= anCount.GetData();
	if (!hsr_stat_begin(segment.nStart, nRange, data.GetRate(), pCond, pValue, pCount, nChannels))
	{
		return EHsAnalResult::BadArgument;
	}
	// 行のまとまりごとに集計=======================================================================
	// チャンネルは独立なので、隣り合う列の組に分けて並列にする
	const int	nUse	= HsPickThreads(nThreads, nRange * nChannels, WORK_PER_THREAD);
	const int	nGroups	= nUse <= 1 ? 1 : static_cast<int>(std::min<int64_t>(nChannels, static_cast<int64_t>(nUse) * 4));
	const int64_t	nStepSize	= std::max<int64_t>(1, data.GetStepSize());
	const int64_t	nInterval	= std::max<int64_t>(1, nTotal / 200);
	for (int64_t y = 0; y < nRange; )
	{
		// 進捗の通知と中止。1スレッドでは通知の位置ごと、複数ではまとまりごと----------------------
		if (pProgress && (nUse > 1 || nDone % nInterval == 0))
		{
			stage.nDone		= y + 1;
			stage.nTotal	= nRange;
			pProgress->OnStage(stage);
			if (!pProgress->OnProgress(nDone, nTotal))
			{
				return EHsAnalResult::Canceled;
			}
		}
		// まとまりの行数---------------------------------------------------------------------------
		int64_t	nRows	= nRange - y;
		if (pProgress)
		{
			const int64_t	nNext	= nInterval - nDone % nInterval;
			nRows = std::min(nRows, nUse <= 1 ? nNext : std::max(nNext, BATCH_BYTES / nStepSize));
		}
		// 全チャンネルの最小、最大、合計、二乗和---------------------------------------------------
		source.SetRange(data, nPos + y, nRows);
		const auto	Add	= [&](int64_t g, int)
		{
			return source.Add(g * nChannels / nGroups, (g + 1) * nChannels / nGroups, bDelay, pValue, pCount);
		};
		if (nGroups <= 1 ? !Add(0, 0) : !HsParallelInvoke(nGroups, std::min(nUse, nGroups), Add))
		{
			return EHsAnalResult::BadArgument;
		}
		y		+= nRows;
		nDone	+= nRows;
	}
	// 平均と標準偏差===============================================================================
	return hsr_stat_end(pValue, pCount, nChannels) ? EHsAnalResult::Ok : EHsAnalResult::BadArgument;
}

//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
// [関数]	HsCalcStat
// [機能]	区間の数だけ統計をとる
// [引数]	data		: 対象のデータ
//			aSegment	: 区間の並び
//			bDelay		: true:遅れの補正をする
//			result		: 結果の出力先
//			pProgress	: 進捗の通知先。nullptr なら通知しない
//			nThreads	: スレッド数。0 は自動
// [戻値]	計算の結果
// [備考]	Ok 以外では result を変えない。小さい区間が多いときは区間ごと、大きい区間はチャンネルごとに並列にする
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
EHsAnalResult HsCalcStat(const CHsDataMF& data, const CHsStatSegmentArray& aSegment, bool bDelay, CHsStatResult& result,
	IHsProgress* pProgress, int nThreads)
{
	if (data.GetChannels() <= 0 || data.GetAbsSteps() <= 0 || aSegment.IsEmpty())
	{
		return EHsAnalResult::NoData;
	}
	CHsStatResult	work;
	if (!work.Init(data, aSegment.GetSize()))
	{
		return EHsAnalResult::NoMemory;
	}
	// 進捗の全体の量-------------------------------------------------------------------------------
	int64_t	nTotal	= 0;
	for (int64_t i = 0; i < aSegment.GetSize(); ++i)
	{
		nTotal += std::clamp<int64_t>(aSegment[i].nRange, 0, INT32_MAX);
	}
	// グループのデータは、区間ごとに作り直さない
	CHsGroupViews	views;
	if (!views.Init(data))
	{
		return EHsAnalResult::NoMemory;
	}
	// 区間ごとの計算-------------------------------------------------------------------------------
	const int64_t	nChannels	= data.GetChannels();
	const int		nUse		= HsPickThreads(nThreads, std::min(nTotal, INT64_MAX / nChannels) * nChannels, WORK_PER_THREAD);
	// まとめて並列にできる小さい区間か
	const auto		IsSmall		= [&aSegment, &data, nChannels](int64_t i)
	{
		const int64_t	nRange	= std::max<int64_t>(aSegment[i].nRange, 0);
		return nRange <= RangeLimit(data) && nRange < WORK_PER_THREAD * 2 / nChannels;
	};
	// まとめる行数の上限。中止を調べる間隔
	const int64_t	nBatchRows	= std::max(std::max<int64_t>(1, nTotal / 200),
		BATCH_BYTES / std::max<int64_t>(1, data.GetStepSize()));
	int64_t	nDone	= 0;
	for (int64_t i = 0; i < aSegment.GetSize(); )
	{
		// 小さい区間の続きをまとめる---------------------------------------------------------------
		int64_t	j		= i;
		int64_t	nRows	= 0;
		while (nUse > 1 && j < aSegment.GetSize() && nRows < nBatchRows && IsSmall(j))
		{
			nRows += std::max<int64_t>(aSegment[j].nRange, 0);
			++j;
		}
		if (j - i >= 2)
		{
			if (pProgress)
			{
				const int64_t	nRange	= std::max<int64_t>(aSegment[i].nRange, 0);
				pProgress->OnStage(HsProgressStage{ i, aSegment.GetSize(), {}, 1, nRange });
				if (!pProgress->OnProgress(nDone, nTotal))
				{
					return EHsAnalResult::Canceled;
				}
			}
			std::atomic<EHsAnalResult>	eError{ EHsAnalResult::Ok };
			HsParallelInvoke(j - i, nUse, [&](int64_t k, int)
			{
				int64_t				nUnused	= 0;
				const EHsAnalResult	eResult	= work.Calc(data, i + k, aSegment[i + k], bDelay, nullptr, nUnused, nTotal,
					{}, 1, &views);
				if (eResult != EHsAnalResult::Ok)
				{
					eError = eResult;
				}
				return eResult == EHsAnalResult::Ok;
			});
			if (eError != EHsAnalResult::Ok)
			{
				return eError;
			}
			nDone	+= nRows;
			i		= j;
			continue;
		}
		// 1区間ずつ(区間の中で並列にする)----------------------------------------------------------
		const EHsAnalResult	eResult	= work.Calc(data, i, aSegment[i], bDelay, pProgress, nDone, nTotal,
			HsProgressStage{ i, aSegment.GetSize() }, nUse, &views);
		if (eResult != EHsAnalResult::Ok)
		{
			return eResult;
		}
		++i;
	}
	if (pProgress && !pProgress->OnProgress(nTotal, nTotal))
	{
		return EHsAnalResult::Canceled;
	}
	result = std::move(work);
	return EHsAnalResult::Ok;
}
