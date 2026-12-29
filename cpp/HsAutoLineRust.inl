//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
//	装置		:	MuFTDR2R 時系列データ表示・解析（C++との境界）
//	ファイル名	:	HsAutoLineRust.inl
//	目的		:	読み取り線の検索を Rust で実行する。core/HsAutoLine.cpp の無名名前空間の中に入れる
//	作成		:	2026/12/27	渡辺　裕朗
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
constexpr int64_t	FOUND_MAX	= 1024;	// 1回の Rust の呼び出しで受け取る線の数の上限

//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
// [関数]	Search
// [機能]	検索を進めて線を加える。進捗を通知する位置で区切って Rust を呼ぶ
// [引数]	data		: 対象のデータ
//			nCh			: 条件のチャンネル
//			nFrom		: 検索を始めるステップ番号
//			bCorrect	: true:遅れ時間有効
//			nMax		: 検索後の線の本数の上限
//			anLine		: 読み取り線の位置の配列
//			pProgress	: 進み具合の通知先、nullptr なら通知しない
//			func		: Rust の検索を呼ぶ処理
// [戻値]	Ok、Canceled、NoMemory
// [備考]	引数は呼ぶ側で調べてあるので、Rust が失敗するのはメモリーの不足などのときだけ
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
template <class FUNC>
EHsAutoLineResult Search(const CHsDataMF& data, int nCh, int64_t nFrom, bool bCorrect, int64_t nMax, CHsInt64Array& anLine,
	IHsProgress* pProgress, FUNC func)
{
	// 検索前からある線の写し。昇順に並べる---------------------------------------------------------
	CHsInt64Array	anOld;
	CHsInt64Array	anFound;
	if (!anOld.SetSize(anLine.GetSize()) || !anFound.SetSize(FOUND_MAX))
	{
		return EHsAutoLineResult::NoMemory;
	}
	std::copy(anLine.GetData(), anLine.GetData() + anLine.GetSize(), anOld.GetData());
	anOld.QuickSort();
	// 検索の始まり。共通の時間軸でないグループのチャンネルは、元の点ごとに、値が始まる位置だけを調べる----
	const HsrData		view		= HsRustData(data, nCh);
	const HsrChannel	channel		= HsRustChannel(data, nCh);
	const int64_t		nDelay		= bCorrect ? data.GetDelaySteps(nCh) : 0;
	const CHsDataGroup*	pGroup		= data.IsCommonAxisChannel(nCh) ? nullptr : &data.GetGroup(data.GetChannelGroup(nCh));
	// 番号 i(位置か行)で調べる位置。調べる点がなければ INT64_MAX
	const auto			Position	= [pGroup, nDelay](int64_t i)
	{
		return !pGroup ? i : i < pGroup->m_nRows ? std::max<int64_t>(pGroup->RowStart(i) - nDelay, 0) : INT64_MAX;
	};
	const int64_t		nSteps		= data.GetSteps();
	const int64_t		nInterval	= std::max<int64_t>(1, (nSteps - nFrom) / PROGRESS_COUNT);
	int64_t				nReport		= nFrom;		// 次に進み具合を知らせる位置
	// 検索-----------------------------------------------------------------------------------------
	for (int64_t i = pGroup ? pGroup->RowFrom(nFrom + nDelay) : nFrom; Position(i) < nSteps && anLine.GetSize() < nMax; )
	{
		const int64_t	nPos	= Position(i);
		if (pProgress && nPos >= nReport)
		{
			nReport	+= ((nPos - nReport) / nInterval + 1) * nInterval;
			if (!pProgress->OnProgress(nPos - nFrom, nSteps - nFrom))
			{
				return EHsAutoLineResult::Canceled;
			}
		}
		const int64_t	nEnd	= pProgress ? std::min(nSteps, nReport) : nSteps;
		int64_t			nFound	= 0;
		i = func(view, channel, i, nEnd, anOld, anFound.GetData(), std::min(FOUND_MAX, nMax - anLine.GetSize()), nFound);
		if (i < 0)
		{
			return EHsAutoLineResult::NoMemory;
		}
		for (int64_t n = 0; n < nFound; ++n)
		{
			if (anLine.Add(anFound[n]) < 0)
			{
				return EHsAutoLineResult::NoMemory;
			}
		}
	}
	return EHsAutoLineResult::Ok;
}

//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
// [関数]	SearchCross
// [機能]	閾値をまたぐ点を検索して線を加える(Alt+A, Alt+M)
// [引数]	元のC++版と同じ
// [戻値]	Ok、Canceled、NoMemory
// [備考]	なし
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
EHsAutoLineResult SearchCross(const CHsDataMF& data, const HsAutoLineCond& cond, int64_t nFrom, bool bCorrect,
	CHsInt64Array& anLine, IHsProgress* pProgress)
{
	int64_t	nMax	= 0;
	if (!Prepare(data, cond, anLine, nMax))
	{
		return EHsAutoLineResult::Ok;
	}
	// 条件ごとに、探す向きと、最初の点がすでに条件を満たすかを決める-------------------------------
	const double	dTh		= cond.dThreshold;
	const double	dFirst	= data.GetData(cond.nItem, nFrom, bCorrect);
	HsrCrossState	state	= { 0, -1, 0, 0, 1, 0 };
	if (cond.nCond == HS_AUTOLINE_ABOVE)
	{
		state.nUp		= 1;
		state.nEnable	= !(dFirst > dTh);
	}
	if (cond.nCond == HS_AUTOLINE_BELOW)
	{
		state.nEnable	= !(dFirst < dTh);
	}
	if (cond.nCond == HS_AUTOLINE_CROSS)
	{
		state.nUp		= dFirst < dTh;
	}
	return Search(data, cond.nItem, nFrom, bCorrect, nMax, anLine, pProgress,
		[&](const HsrData& view, const HsrChannel& channel, int64_t nTop, int64_t nEnd, const CHsInt64Array& anOld,
			int64_t* pFound, int64_t nFoundMax, int64_t& nFound)
		{
			return hsr_line_cross(&view, &channel, nTop, nEnd, bCorrect, cond.nCond, dTh, cond.nContinue, &state,
				anOld.GetData(), anOld.GetSize(), pFound, nFoundMax, &nFound);
		});
}

//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
// [関数]	SearchBand
// [機能]	指定値±誤差の範囲に入る点と出る点を検索して線を加える(Alt+V)
// [引数]	元のC++版と同じ
// [戻値]	Ok、Canceled、NoMemory
// [備考]	なし
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
EHsAutoLineResult SearchBand(const CHsDataMF& data, const HsAutoLineCond& cond, int64_t nFrom, bool bCorrect,
	CHsInt64Array& anLine, IHsProgress* pProgress)
{
	int64_t	nMax	= 0;
	if (!Prepare(data, cond, anLine, nMax))
	{
		return EHsAutoLineResult::Ok;
	}
	HsrBandState	state	= { -1, nFrom, 0, 0 };
	return Search(data, cond.nItem, nFrom, bCorrect, nMax, anLine, pProgress,
		[&](const HsrData& view, const HsrChannel& channel, int64_t nTop, int64_t nEnd, const CHsInt64Array& anOld,
			int64_t* pFound, int64_t nFoundMax, int64_t& nFound)
		{
			return hsr_line_band(&view, &channel, nTop, nEnd, bCorrect, cond.nCond, cond.dThreshold - cond.dBand,
				cond.dThreshold + cond.dBand, &state, anOld.GetData(), anOld.GetSize(), pFound, nFoundMax, &nFound);
		});
}
