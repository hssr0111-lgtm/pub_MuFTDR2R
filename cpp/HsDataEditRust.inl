//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
//	装置		:	MuFTDR2R 時系列データ表示・解析（C++との境界）
//	ファイル名	:	HsDataEditRust.inl
//	目的		:	周波数の変換を Rust で実行する。lib/HsMeas/HsDataEdit.cpp の ChangeFreq の代わりに入れる
//	作成		:	2026/12/27	渡辺　裕朗
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
// [関数]	CHsDataEdit::ChangeFreq
// [機能]	周波数を線形補間で変換する。開始時刻は変えない
// [引数]	HsDataEdit.h を参照
// [戻値]	Ok 以外は data を変えない
// [備考]	補間のほかは、元のC++版と同じ。疎な表は密にしてから、グループのあるデータは共通の時間軸に引き伸ばしてから変換する
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
EHsEditResult CHsDataEdit::ChangeFreq(CHsDataMF& data, float fFreqHz, IHsProgress* pProgress)
{
	if (data.IsSparse())
	{
		return RunDense(data, pProgress, [&](CHsDataMF& dense) { return ChangeFreq(dense, fFreqHz, pProgress); });
	}
	if (data.IsGrouped())
	{
		return RunExpanded(data, pProgress, [&](CHsDataMF& flat) { return ChangeFreq(flat, fFreqHz, pProgress); });
	}
	// 条件チェック=================================================================================
	if (data.m_nAbsSteps <= 0 || data.GetChannels() <= 0)
	{
		return EHsEditResult::NoData;
	}
	const float	fOldFreq	= data.GetSmpRateHz();
	if (!(fFreqHz > 0.0f) || !std::isfinite(fFreqHz) || !(fOldFreq > 0.0f))
	{
		return EHsEditResult::BadArgument;
	}
	// 変換後のステップ数と周波数===================================================================
	// 旧版と丸めを合わせる。比は float、途中の計算は double
	const float		fRatio	= fOldFreq / fFreqHz;
	const double	dSteps	= static_cast<double>(static_cast<float>(data.m_nAbsSteps)) / static_cast<double>(fRatio);
	if (!(dSteps < static_cast<double>(HS_EDIT_MAX_STEPS) + 1.0))
	{
		return EHsEditResult::TooLarge;
	}
	const int64_t	nSteps		= static_cast<int64_t>(dSteps);
	const int64_t	nStepSize	= data.m_dwStepSize;
	const float		fSmpRate	= static_cast<float>(static_cast<double>(data.m_fSmpRate) / static_cast<double>(fRatio));
	if (nSteps <= 0 || !(fSmpRate > 0.0f) || !std::isfinite(fSmpRate))
	{
		return EHsEditResult::BadArgument;
	}
	if (!FitsSize(nSteps, nStepSize))
	{
		return EHsEditResult::TooLarge;
	}
	// 変換後のデータの作成=========================================================================
	try
	{
		CHsDataMF	work;
		// ヘッダーとチャンネルの設定、領域の確保---------------------------------------------------
		CopyHeader(data, work, nSteps);
		work.m_fSmpRate	= fSmpRate;
		work.m_aScale	= data.m_aScale;
		work.m_aScale.CalcOffset(work.m_fSmpRate, work.m_nSmpRateType);
		if (!work.m_abData.SetSize(nSteps * nStepSize))
		{
			return EHsEditResult::NoMemory;
		}
		CHsArray<HsrChannel>	aChannel;
		if (!aChannel.SetSize(data.GetChannels()))
		{
			return EHsEditResult::NoMemory;
		}
		for (int j = 0; j < data.GetChannels(); ++j)
		{
			aChannel[j] = HsRustChannel(data, j);
		}
		// 全ステップの補間。進捗を通知する位置で区切って Rust を呼ぶ-------------------------------
		const HsrData	view		= HsRustTable(data);
		const int64_t	nInterval	= pProgress ? Interval(nSteps) : nSteps;
		for (int64_t i = 0; i < nSteps; i += nInterval)
		{
			if (!Notify(pProgress, i, nSteps))
			{
				return EHsEditResult::Canceled;
			}
			if (!hsr_resample(&view, aChannel.GetData(), aChannel.GetSize(), fRatio, i, std::min(nInterval, nSteps - i),
				work.m_abData.GetData() + i * nStepSize))
			{
				return EHsEditResult::BadArgument;
			}
		}
		if (!Notify(pProgress, nSteps, nSteps))
		{
			return EHsEditResult::Canceled;
		}
		data = std::move(work);
		return EHsEditResult::Ok;
	}
	catch (const std::bad_alloc&)
	{
		return EHsEditResult::NoMemory;
	}
}
