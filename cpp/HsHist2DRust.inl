//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
//	装置		:	MuFTDR2R 時系列データ表示・解析（C++との境界）
//	ファイル名	:	HsHist2DRust.inl
//	目的		:	2次元頻度の数え上げを Rust で実行する。core/HsHist2D.cpp の HsCalcHist2D の代わりに入れる
//	作成		:	2026/12/27	渡辺　裕朗
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
// [関数]	HsCalcHist2D
// [機能]	2つのチャンネルの値を、区分ごとに数える(遅れ補正あり)
// [引数]	HsHist2D.h を参照
// [戻値]	Ok、NoData、BadArgument、NoMemory、Canceled
// [備考]	進捗を通知する位置で区切って Rust を呼ぶ。周波数ごとの表を持つデータでは、周波数の高い方(同じならX)の
//			チャンネルの行で数え、もう一方はその行の始まる位置の値を使う
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
EHsAnalResult HsCalcHist2D(const CHsDataMF& data, const HsHist2DAxis& x, const HsHist2DAxis& y, int64_t nStart, int64_t nEnd,
	CHsHist2DResult& result, IHsProgress* pProgress)
{
	// 条件チェック=================================================================================
	if (data.GetAbsSteps() <= 0)
	{
		return EHsAnalResult::NoData;
	}
	if (!CheckAxis(x, data) || !CheckAxis(y, data) || x.nChannel == y.nChannel)
	{
		return EHsAnalResult::BadArgument;
	}
	// 結果の準備===================================================================================
	const int64_t	nCells	= static_cast<int64_t>(x.nBins) * y.nBins;
	CHsHist2DResult	work;
	if (x.nBins > MAX_CELLS || y.nBins > MAX_CELLS || nCells > MAX_CELLS || !work.m_adwCount.SetSize(nCells))
	{
		return EHsAnalResult::NoMemory;
	}
	work.m_x		= x;
	work.m_y		= y;
	work.m_nDigitX	= data.GetChannel(x.nChannel).GetDigit();
	work.m_nDigitY	= data.GetChannel(y.nChannel).GetDigit();

	// 数える点を決める=============================================================================
	// 周波数の高い方のチャンネルが共通の時間軸でなければ、そのグループの行で数える
	nStart	= std::max<int64_t>(nStart, 0);
	nEnd	= std::min(nEnd, data.GetAbsSteps());
	const auto	Rate	= [&data](int nCh)
	{
		const CHsDataGroup&	group	= data.GetGroup(data.GetChannelGroup(nCh));
		return group.GetRatioDen() / group.GetRatioNum();
	};
	const bool		bHighY	= data.IsGrouped() && Rate(y.nChannel) > Rate(x.nChannel);
	const int		nHigh	= bHighY ? y.nChannel : x.nChannel;
	CHsGroupViews	views;
	if (!views.Init(data))
	{
		return EHsAnalResult::NoMemory;
	}
	const CHsDataMF*	pView	= views.Find(nHigh);
	if (pView)
	{
		nStart	= data.RowFrom(nHigh, nStart);
		nEnd	= data.RowFrom(nHigh, nEnd);
	}
	// 軸のチャンネルの読み方。同じ時間軸のグループなら行、違う時間軸なら行の始まる位置で読む
	const auto	Axis	= [&](const HsHist2DAxis& axis)
	{
		const int	nCh		= axis.nChannel;
		HsrAxis		out		= {};
		if (pView && data.GetGroup(data.GetChannelGroup(nCh)).IsSameAxis(data.GetGroup(data.GetChannelGroup(nHigh))))
		{
			const CHsDataMF&	view	= *views.Find(nCh);
			out.data	= HsRustTable(view);
			out.channel	= HsRustChannel(view, views.Column(nCh));
		}
		else
		{
			out.data	= HsRustData(data, nCh);
			out.channel	= HsRustChannel(data, nCh);
			if (pView)
			{
				out.rows	= HsRustTimeAxis(data.GetGroup(data.GetChannelGroup(nHigh)));
			}
		}
		out.dFrom	= axis.dFrom;
		out.dTo		= axis.dTo;
		out.dTick	= axis.dTick;
		out.nBins	= axis.nBins;
		return out;
	};
	// データを数える===============================================================================
	const HsrAxis	axisX	= Axis(x);
	const HsrAxis	axisY	= Axis(y);
	for (int64_t i = nStart; i < nEnd; )
	{
		if (pProgress && !pProgress->OnProgress(i - nStart, nEnd - nStart))
		{
			return EHsAnalResult::Canceled;
		}
		const int64_t	nSteps	= pProgress ? std::min<int64_t>(nEnd - i, 4096) : nEnd - i;
		if (!hsr_hist2d_add(&axisX, &axisY, i, nSteps, work.m_adwCount.GetData(), nCells))
		{
			return EHsAnalResult::BadArgument;
		}
		i += nSteps;
	}
	// 結果の受け渡し===============================================================================
	result = std::move(work);
	return EHsAnalResult::Ok;
}
