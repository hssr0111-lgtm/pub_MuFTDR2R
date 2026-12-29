//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
//	装置		:	MuFTDR2R 時系列データ表示・解析（C++との境界）
//	ファイル名	:	HsFilterRust.inl
//	目的		:	フィルターの計算と書き込みを Rust で実行する。lib/HsMeas/HsFilter.cpp の計算の関数の代わりに入れる
//	作成		:	2026/12/27	渡辺　裕朗
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
#include <atomic>
#include <cfloat>
#include <cmath>

namespace
{
	//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
	// [関数]	Smooth
	// [機能]	移動平均と中央値の計算
	// [引数]	元のC++版と同じ
	// [戻値]	Ok、NoMemory、Canceled
	// [備考]	まとまりの分け方と進捗の通知は元のC++版と同じ。まとまりごとに Rust を呼ぶ
	//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
	EHsAnalResult Smooth(const CHsDataMF& data, const HsFilterParam& param, int64_t nStart, int64_t nLen,
		CHsFloatArray& afRes, IHsProgress* pProgress, int nThreads)
	{
		// 作業配列の確保---------------------------------------------------------------------------
		const int64_t		nCount		= param.nAvgCount;
		const bool			bMedian		= param.eType == EHsFilterType::Median;
		const int			nUse		= HsPickThreads(nThreads, std::min(nLen, INT64_MAX / nCount) * nCount, WORK_PER_THREAD);
		// 分けなくてよいときは、続けて計算する。中央値は、まとまりごとに並べ直すため
		const int64_t		nBlock		= nUse <= 1 && !pProgress ? std::max<int64_t>(nLen, 1) : BlockSize(nLen, SMOOTH_UNIT, nUse);
		const int64_t		nBlocks		= bMedian ? (nLen + nBlock - 1) / nBlock : 0;
		CHsFloatArray		afVal;
		CHsFloatArray		afLowest;
		if (!afVal.SetSize(nLen + nCount) || !afRes.SetSize(nLen) || !afLowest.SetSize(nBlocks))
		{
			return EHsAnalResult::NoMemory;
		}
		// 前後を含む作業配列の準備。無効な値とデータの外は FLT_MAX---------------------------------
		const HsrData		view		= HsRustData(data, param.nChannel);
		const HsrChannel	channel		= HsRustChannel(data, param.nChannel);
		std::atomic<bool>	bFailed{ false };
		ForBlocks(nLen + nCount, NOTIFY_UNIT, nUse, nullptr, 0, [&](int64_t nFrom, int64_t nTo, int)
		{
			if (!hsr_filter_read(&view, &channel, nStart - nCount / 2 + nFrom, 1, afVal.GetData() + nFrom, nTo - nFrom))
			{
				bFailed = true;
			}
		});
		// 中央値で、有効な値のない区間が前の区間から引き継ぐ値
		if (bFailed || (bMedian
			&& !hsr_filter_lowest(afVal.GetData(), afVal.GetSize(), nCount, nBlock, afLowest.GetData(), nBlocks)))
		{
			return EHsAnalResult::NoMemory;
		}
		// 等しい値の並びは標準ライブラリの並べ替えで決まるので、-0.0 があるときだけ、0 になった中央値を元の
		// C++版と同じ並べ替えで求め直す。0 の符号のほかは変わらない
		const bool			bMinusZero	= bMedian && std::any_of(afVal.GetData(), afVal.GetData() + afVal.GetSize(),
			[](float f) { return f == 0.0f && std::signbit(f); });
		CHsFloatArray		afTmp;
		if (bMinusZero && !afTmp.SetSize(nCount * nUse))
		{
			return EHsAnalResult::NoMemory;
		}
		const auto			SortZero	= [&](int64_t nFrom, int64_t nTo, int nThread)
		{
			float*	pTmp	= afTmp.GetData() + nCount * nThread;
			for (int64_t i = nFrom; i < nTo; ++i)
			{
				if (afRes[i] == 0.0f)
				{
					const float*	pVal	= afVal.GetData() + i;
					float*			pEnd	= std::copy_if(pVal, pVal + nCount, pTmp, [](float f) { return f != FLT_MAX; });
					std::sort(pTmp, pEnd);
					afRes[i] = pEnd > pTmp ? pTmp[(pEnd - pTmp) / 2] : afRes[i];
				}
			}
		};
		// 区間ごとの計算---------------------------------------------------------------------------
		const bool	bDone	= ForBlocks(nLen, nBlock, nUse, pProgress, nLen, [&](int64_t nFrom, int64_t nTo, int nThread)
		{
			float*	pLowest	= bMedian ? afLowest.GetData() + nFrom / nBlock : nullptr;
			if (!hsr_filter_smooth(afVal.GetData() + nFrom, nCount, bMedian, pLowest, afRes.GetData() + nFrom, nTo - nFrom))
			{
				bFailed = true;
			}
			if (bMinusZero)
			{
				SortZero(nFrom, nTo, nThread);
			}
		});
		return !bDone ? EHsAnalResult::Canceled : bFailed ? EHsAnalResult::NoMemory : EHsAnalResult::Ok;
	}

	//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
	// [関数]	Frequency
	// [機能]	周波数のフィルター。FFT をして、通さない区画を 0 にしてから逆変換する
	// [引数]	元のC++版と同じ
	// [戻値]	Ok、NoMemory、Canceled
	// [備考]	点数が MAX_FFT_POINTS を超えるときは NoMemory
	//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
	EHsAnalResult Frequency(const CHsDataMF& data, const HsFilterParam& param, int64_t nStart, int64_t nSteps,
		CHsFloatArray& afV, IHsProgress* pProgress)
	{
		if (nSteps > MAX_FFT_POINTS)
		{
			return EHsAnalResult::NoMemory;
		}
		// FFT の点数(nSteps の2倍以上の2のべき)と、開始位置の1点前からの値------------------------------
		int	nFft	= 2;
		while (nFft < nSteps * 2)
		{
			nFft *= 2;
		}
		const HsrData		view	= HsRustData(data, param.nChannel);
		const HsrChannel	channel	= HsRustChannel(data, param.nChannel);
		CHsFloatArray		afSrc;
		if (!afV.SetSize(nFft) || !afSrc.SetSize(nSteps + 1)
			|| !hsr_filter_read(&view, &channel, nStart - 1, 0, afSrc.GetData(), nSteps + 1))
		{
			return EHsAnalResult::NoMemory;
		}
		// 無効な区間を補間したデータの作成---------------------------------------------------------
		for (int64_t i = 0; i < nSteps; )
		{
			if (!Notify(pProgress, i, nSteps))
			{
				return EHsAnalResult::Canceled;
			}
			i = hsr_filter_fill_gaps(afSrc.GetData(), channel.fMinLimit, channel.fMaxLimit, i, afV.GetData(), nSteps);
			if (i < 0)
			{
				return EHsAnalResult::NoMemory;
			}
		}
		FillOutside(afV, nSteps);		// 元のC++版の関数。端で折り返した値で埋める
		// 変換して、通さない区画を消してから逆変換する。余分に足した点は捨てる---------------------
		const int	nKind	= param.eType == EHsFilterType::LowPass ? 0 : param.eType == EHsFilterType::HighPass ? 1 : 2;
		CHsFftWork	work;
		if (!HsRealFFT(afV.GetData(), nFft, false, work)
			|| !hsr_filter_cut(afV.GetData(), nFft, data.GetSmpRateHz(), nKind, param.dValue1, param.dValue2))
		{
			return EHsAnalResult::NoMemory;
		}
		if (pProgress && !pProgress->OnProgress(0, 1))
		{
			return EHsAnalResult::Canceled;
		}
		const bool	bOk	= HsRealFFT(afV.GetData(), nFft, true, work) && afV.SetSize(nSteps);
		return bOk ? EHsAnalResult::Ok : EHsAnalResult::NoMemory;
	}

	//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
	// [関数]	Calculus
	// [機能]	微分と積分
	// [引数]	元のC++版と同じ
	// [戻値]	Ok、NoMemory、Canceled
	// [備考]	旧版は最後の1点を計算しない。微分は先頭が 0、積分は末尾が 0 のまま。
	//			積分は足す順番で結果が変わるので、1スレッドで行う
	//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
	EHsAnalResult Calculus(const CHsDataMF& data, const HsFilterParam& param, int64_t nStart, int64_t nSteps,
		CHsFloatArray& afV, IHsProgress* pProgress, int nThreads)
	{
		const HsrData		view	= HsRustData(data, param.nChannel);
		const HsrChannel	channel	= HsRustChannel(data, param.nChannel);
		const bool			bDiff	= param.eType == EHsFilterType::Differential;
		const int			nUse	= bDiff ? HsPickThreads(nThreads, nSteps, POINTS_PER_THREAD) : 1;
		CHsFloatArray		afSrc;						// スレッドごとの、読んだ値
		double				dSum	= 0.0;
		std::atomic<bool>	bFailed{ false };
		if (!afV.SetSize(nSteps) || !afSrc.SetSize((NOTIFY_UNIT + 1) * nUse))
		{
			return EHsAnalResult::NoMemory;
		}
		const bool	bDone	= ForBlocks(nSteps - 1, BlockSize(nSteps - 1, NOTIFY_UNIT, nUse), nUse, pProgress, nSteps,
			[&](int64_t nFrom, int64_t nTo, int nThread)
		{
			float*	pSrc	= afSrc.GetData() + (NOTIFY_UNIT + 1) * nThread;
			if (!hsr_filter_read(&view, &channel, nStart + nFrom, 0, pSrc, nTo - nFrom + 1)
				|| !hsr_filter_calculus(pSrc, channel.fMinLimit, channel.fMaxLimit, param.dValue1,
					bDiff ? nullptr : &dSum, afV.GetData() + nFrom + (bDiff ? 1 : 0), nTo - nFrom))
			{
				bFailed = true;
			}
		});
		return !bDone ? EHsAnalResult::Canceled : bFailed ? EHsAnalResult::NoMemory : EHsAnalResult::Ok;
	}
}

//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
// [関数]	HsApplyFilter
// [機能]	フィルターをかけて、結果を新しいチャンネルにする(同じTAGがあれば上書き)
// [引数]	HsFilter.h を参照
// [戻値]	Ok、NoData、BadArgument、NoMemory、Canceled
// [備考]	結果の書き込みのほかは、元のC++版と同じ。共通の時間軸でないグループのチャンネルは、
//			そのグループの行(元の点)で計算する
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
EHsAnalResult HsApplyFilter(CHsDataMF& data, const HsFilterParam& param, const char* pszNewTag, IHsProgress* pProgress,
	CHsFloatArray* pValues, int nThreads)
{
	// 条件チェック=================================================================================
	const int64_t	nAbs	= data.GetAbsSteps();
	const int		ch		= param.nChannel;
	if (nAbs <= 0 || data.GetChannels() <= 0)
	{
		return EHsAnalResult::NoData;
	}
	if (ch < 0 || ch >= data.GetChannels() || data.GetChannel(ch).IsBitData() || !pszNewTag || !CheckParam(param)
		|| param.nStart < 0 || param.nStart >= nAbs)
	{
		return EHsAnalResult::BadArgument;
	}
	// 書き込み先と範囲=============================================================================
	const CHsString	strTag	= pszNewTag;
	int				nDst	= data.Tag2Index(strTag);
	if (nDst < 0 && (strTag.IsEmpty() || CHsConv::Utf8ToSjis(strTag).GetLength() > MAX_TAG_BYTES))
	{
		return EHsAnalResult::BadArgument;
	}
	const bool		bSmooth	= param.eType == EHsFilterType::MovingAvg || param.eType == EHsFilterType::Median;
	const int64_t	nStart	= param.nStart;
	// 旧版にない上限。データより後ろは指定できない
	int64_t			nEnd	= (param.nEnd <= nStart || param.nEnd > nAbs) ? nAbs : param.nEnd;
	if (bSmooth)
	{
		if (nStart + param.nAvgCount / 2 >= nAbs)
		{
			return EHsAnalResult::BadArgument;
		}
	}

	// グループの行で計算するときは、行の範囲にする=================================================
	const bool		bRows	= !data.IsCommonAxisChannel(ch);
	const int		nGroup	= bRows ? data.GetChannelGroup(ch) : -1;
	CHsDataMF		rows;
	HsFilterParam	calc	= param;
	int64_t			nFrom	= nStart;
	int64_t			nTo		= nEnd;
	if (bRows)
	{
		if (!rows.AssignGroupView(data, nGroup))
		{
			return EHsAnalResult::NoMemory;
		}
		calc.nChannel	= data.GetGroupColumn(ch);
		nFrom			= data.RowFrom(ch, nStart);
		nTo				= nEnd >= nAbs ? rows.GetAbsSteps() : data.RowFrom(ch, nEnd);
		if (nFrom >= nTo || (bSmooth && nFrom + param.nAvgCount / 2 >= rows.GetAbsSteps()))
		{
			return EHsAnalResult::BadArgument;
		}
	}
	const CHsDataMF&	input	= bRows ? rows : data;

	// フィルターの計算=============================================================================
	CHsFloatArray	afRes;
	EHsAnalResult	eResult	= EHsAnalResult::Ok;
	switch (param.eType)
	{
	case EHsFilterType::MovingAvg:
	case EHsFilterType::Median:
		eResult = Smooth(input, calc, nFrom, nTo - nFrom, afRes, pProgress, nThreads);
		break;
	case EHsFilterType::LowPass:
	case EHsFilterType::HighPass:
	case EHsFilterType::BandPass:
		eResult = Frequency(input, calc, nFrom, nTo - nFrom, afRes, pProgress);
		break;
	default:
		eResult = Calculus(input, calc, nFrom, nTo - nFrom, afRes, pProgress, nThreads);
		break;
	}
	if (eResult != EHsAnalResult::Ok)
	{
		return eResult;
	}

	// 結果のチャンネルの準備=======================================================================
	// 作業用の写しに書いて、成功したら入れ替える
	CHsDataMF			work;
	CHsScaleDataArray	aAdd;
	// 同じTAGがなければ、元のチャンネルの写しを追加する
	if (nDst < 0)
	{
		CHsScaleData	scale	= data.GetChannel(ch);
		scale.SetTagName(strTag);
		scale.SetSave(false);		// 旧版と同じ
		scale.SetValidBits(0);		// 計算した値なので、元の分解能は当てはまらない
		if (aAdd.Add(scale) < 0)
		{
			return EHsAnalResult::NoMemory;
		}
	}
	const EHsLoadResult	eCopy	= work.AssignAppended(data, aAdd, pProgress, nGroup);
	if (eCopy != EHsLoadResult::Ok)
	{
		return eCopy == EHsLoadResult::Canceled ? EHsAnalResult::Canceled : EHsAnalResult::NoMemory;
	}
	nDst = work.Tag2Index(strTag);
	if (nDst < 0)
	{
		return EHsAnalResult::BadArgument;		// TAGの前後の空白などで見つからない
	}
	// 違うグループのチャンネル(共通の時間軸を除く)に書き戻すときは、引き伸ばしてから書く
	const bool	bSameGroup	= bRows && work.GetChannelGroup(nDst) == nGroup;
	if (!bSameGroup && !work.IsCommonAxisChannel(nDst))
	{
		const EHsLoadResult	eExpand	= work.AskExpandGroups(pProgress);
		if (eExpand != EHsLoadResult::Ok)
		{
			return eExpand == EHsLoadResult::Canceled ? EHsAnalResult::Canceled : EHsAnalResult::NoMemory;
		}
	}
	work.SetDeviceName(nDst, HsFilterDeviceName(param.eType));
	// 結果の書き込み===============================================================================
	// 書く先と範囲。同じグループなら行の単位。共通の時間軸のチャンネルに行の結果を書くときは、位置の範囲にする
	CHsDataMF			out;
	int					nSrcCol		= ch;
	int					nDstCol		= nDst;
	int64_t				nWriteFrom	= nFrom;
	int64_t				nWriteTo	= nTo;
	const CHsDataGroup*	pMap		= nullptr;		// 位置から行にするときのグループ
	if (bSameGroup)
	{
		if (!out.AssignGroupView(work, nGroup))
		{
			return EHsAnalResult::NoMemory;
		}
		nSrcCol	= work.GetGroupColumn(ch);
		nDstCol	= work.GetGroupColumn(nDst);
	}
	else if (bRows)
	{
		pMap		= &data.GetGroup(nGroup);
		nWriteFrom	= std::clamp<int64_t>(pMap->RowStart(nFrom), 0, nAbs);
		nWriteTo	= std::clamp<int64_t>(pMap->RowStart(nTo), nWriteFrom, nAbs);
	}
	// 書く表と、元のチャンネル
	const CHsDataMF&	target	= bSameGroup ? out : work;
	const bool			bOther	= work.IsGrouped() && work.GetChannelGroup(ch) != work.GetChannelGroup(nDst);
	HsrFilterTarget		info	= {};
	info.data			= bSameGroup ? HsRustTable(out) : HsRustData(work, nDst);
	info.other			= bOther ? HsRustData(work, ch) : HsrData{};
	info.source			= HsRustChannel(target, nSrcCol);
	info.dest			= HsRustChannel(target, nDstCol);
	info.valueRows		= pMap ? HsRustTimeAxis(*pMap) : HsrTimeAxis{};
	info.nValueFirst	= nFrom;
	info.nSame			= nDstCol == nSrcCol;
	// 遅れのあるチャンネルがあると、遅れ補正をする書き込みで複数の点が同じ行になることがあるので、順に書く。
	// なければ、まとまりごとに書く行だけを渡す。スレッドの間で重ならない
	uint8_t* const		pRaw		= const_cast<uint8_t*>(info.data.pRaw);	// work は変更できる。書くための関数がない
	const bool			bSameRow	= target.GetSteps() != target.GetAbsSteps();
	const int64_t		nWrite		= nWriteTo - nWriteFrom;
	const int			nUse		= bSameRow ? 1 : HsPickThreads(nThreads, nWrite, POINTS_PER_THREAD);
	std::atomic<bool>	bFailed{ false };
	const bool			bDone		= ForBlocks(nWrite, BlockSize(nWrite, NOTIFY_UNIT, nUse), nUse, pProgress, nWrite,
		[&](int64_t nBegin, int64_t nLast, int)
	{
		HsrFilterTarget	part	= info;
		part.nFirst	= bSameRow ? 0 : nWriteFrom + nBegin;
		if (!hsr_filter_write(&part, pRaw + part.nFirst * info.data.nStepSize, bSameRow ? info.data.nAbsSteps : nLast - nBegin,
			nWriteFrom + nBegin, nWriteFrom + nLast, afRes.GetData(), afRes.GetSize()))
		{
			bFailed = true;
		}
	});
	if (bFailed)
	{
		return EHsAnalResult::BadArgument;
	}
	if (!bDone)
	{
		return EHsAnalResult::Canceled;
	}
	// データの入れ替え=============================================================================
	data = std::move(work);
	if (pValues)
	{
		*pValues = std::move(afRes);
	}
	return EHsAnalResult::Ok;
}
