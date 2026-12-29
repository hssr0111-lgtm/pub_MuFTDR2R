//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
//	装置		:	MuFTDR2R 時系列データ表示・解析（C++との境界）
//	ファイル名	:	HsIntegAnalRust.cpp
//	目的		:	積算の足し込みを Rust で実行する。MuFTDR2 の core/HsIntegAnal.cpp の代わりにビルドする。
//					統計は CHsStatResult、式の計算は CHsFuncParser を C++ から呼ぶ
//	作成		:	2026/12/27	渡辺　裕朗
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
#include "core/HsIntegAnal.h"

#include <algorithm>
#include <utility>

#include "HsRustData.h"
#include "lib/HsFuncParser/HsFuncParser.h"
#include "lib/base/HsNumText.h"

namespace
{
	constexpr int		MAX_POSITIONS		= 100000;	// 読み取り線の数の上限
	constexpr int64_t	PROGRESS_INTERVAL	= 4096;		// 進捗を通知する間隔 [ステップ]

	//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
	// [関数]	CalcLineStat
	// [機能]	1本の読み取り線の統計を、区分を先に、全体を後に計算する
	// [引数]	data		: 対象のデータ
	//			info		: 積算の定義(位置はデータ番号)
	//			stat		: 結果の格納先
	//			nLine		: 読み取り線の番号
	//			nLines		: 読み取り線の数
	//			nStart		: 遅れを加えた開始位置
	//			nLength		: 積算する長さ
	//			bDelay		: 遅れの補正をするか
	//			pProgress	: 進捗の通知先。nullptr 可
	//			nThreads	: 統計のスレッド数。0 は自動
	//			views		: 行の単位で計算するグループのデータ
	// [戻値]	Ok、または統計の失敗の内容
	// [備考]	なし
	//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
	EHsAnalResult CalcLineStat(const CHsDataMF& data, const CHsIntegralDataArray& info, CHsStatResult& stat, int nLine,
		int nLines, int64_t nStart, int64_t nLength, bool bDelay, IHsProgress* pProgress, int nThreads,
		const CHsGroupViews& views)
	{
		const int	nMulti	= info.m_rngInfo.GetMultiCount();
		int64_t		nDone	= 0;
		for (int i = 0; i <= nMulti; ++i)
		{
			const int	k	= i < nMulti ? i + 1 : 0;
			const HsStatSegment	segment{ nStart + info.m_rngInfo.m_naDelay[k], info.m_rngInfo.m_naRange[k] };
			const int64_t		nRow	= static_cast<int64_t>(nLine) * (nMulti + 1) + i;
			const EHsAnalResult	eResult	= stat.Calc(data, nRow, segment, bDelay, pProgress, nDone,
				std::max<int64_t>(1, nLength), HsProgressStage{ nLine, nLines, HS_PHASE_AVERAGE }, nThreads, &views);
			if (eResult != EHsAnalResult::Ok)
			{
				return eResult;
			}
		}
		return EHsAnalResult::Ok;
	}

	//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
	// [関数]	AccumulateLine
	// [機能]	1本の読み取り線の値を、ステップごとに総計と区分へ足し込む
	// [引数]	info		: 積算の定義(位置はデータ番号)
	//			aItem		: 項目ごとのチャンネルと上下限
	//			nLine		: 読み取り線の番号
	//			nLines		: 読み取り線の数
	//			nStart		: 遅れを加えた開始位置
	//			nLength		: 積算する長さ
	//			bDelay		: 遅れの補正をするか
	//			pSum		: この読み取り線の積算値。区分、項目の順に並び、区分 0 は総計
	//			pProgress	: 進捗の通知先。nullptr 可
	// [戻値]	false:中止か、定義の誤り
	// [備考]	進捗を通知する位置で区切って Rust を呼ぶ。区切り方で結果は変わらない。
	//			共通の時間軸でないグループのチャンネルは、元の点を足した合計に、1点の時間の比を掛ける
	//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
	bool AccumulateLine(const CHsIntegralDataArray& info, const CHsArray<HsrIntegItem>& aItem, int nLine, int nLines,
		int64_t nStart, int64_t nLength, bool bDelay, double* pSum, IHsProgress* pProgress)
	{
		// 区分の開始位置と番号。開始位置がなければ、全部を最初の区分に足す。区分がなければ渡さない
		constexpr int64_t	TOP			= 0;
		const bool			bNoPos		= info.m_naPos.IsEmpty();
		const int64_t*		pStepPos	= bNoPos ? &TOP : info.m_naPos.GetData();
		const int64_t		nStepPos	= !info.IsStepCalc() ? 0 : bNoPos ? 1 : info.m_naPos.GetSize();
		if (nStepPos > info.m_naType.GetSize())
		{
			return false;
		}
		int64_t	nSwitched	= 0;
		for (int64_t y = 0; y < nLength; )
		{
			int64_t	nSteps	= nLength - y;
			if (pProgress)
			{
				pProgress->OnStage(HsProgressStage{ nLine, nLines, HS_PHASE_INTEGRAL, y, nLength });
				if (!pProgress->OnProgress(y, nLength))
				{
					return false;
				}
				nSteps = std::min(nSteps, PROGRESS_INTERVAL);
			}
			if (!hsr_integ_add(aItem.GetData(), aItem.GetSize(), nStart, y, nSteps, bDelay, pStepPos,
				info.m_naType.GetData(), nStepPos, &nSwitched, pSum, info.StepCount()))
			{
				return false;
			}
			y += nSteps;
		}
		return hsr_integ_end(aItem.GetData(), aItem.GetSize(), pSum, info.StepCount()) != 0;
	}

	//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
	// [関数]	SetFormulaVars
	// [機能]	式で使う固定の変数と、チャンネルの平均値の変数を設定する
	// [引数]	parser		: 式の計算器
	//			data		: 対象のデータ
	//			stat		: 計算済みの統計
	//			nRow		: この読み取り線の全体の統計の行
	//			nLength		: 積算する長さ
	//			strError	: 失敗の内容の出力先
	// [戻値]	false:式の計算の失敗
	// [備考]	なし
	//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
	bool SetFormulaVars(CHsFuncParser& parser, const CHsDataMF& data, const CHsStatResult& stat, int64_t nRow,
		int64_t nLength, CHsString& strError)
	{
		double		dVal	= 0.0;
		CHsString	str;
		str.Format("Sys_Steps=%d", static_cast<int>(nLength));
		if (parser.Calculate(str, &dVal) != CHsFuncParser::STATEMENT_OK)
		{
			strError = "固定データの入力データセット中にエラー\n" + str;
			return false;
		}
		str = CHsString("Sys_SmpRateHz=") + HsFormatG(data.GetSmpRateHz());
		if (parser.Calculate(str, &dVal) != CHsFuncParser::STATEMENT_OK)
		{
			strError = "固定データの入力データセット中にエラー\n" + str;
			return false;
		}
		// チャンネルの平均値の変数-----------------------------------------------------------------
		for (int x = 0; x < data.GetChannels(); ++x)
		{
			// 旧版は %g (有効6桁)の文字列で渡す
			str = CHsString("Avg_") + data.GetChannel(x).GetTagName() + "="
				+ HsFormatG(stat.GetValue(HS_STAT_AVG, nRow, x));
			if (parser.Calculate(str, &dVal) != CHsFuncParser::STATEMENT_OK)
			{
				strError = "平均値の入力中にエラーが発生しました\n" + str;
				return false;
			}
		}
		return true;
	}

	//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
	// [関数]	CalcItemValues
	// [機能]	項目と区分ごとに、後処理の後の値を求める
	// [引数]	parser		: 変数を設定した式の計算器
	//			info		: 積算の定義
	//			pSum		: この読み取り線の積算値
	//			pValue		: 値の格納先。並びは pSum と同じ
	//			strError	: 失敗の内容の出力先
	// [戻値]	false:式の計算の失敗
	// [備考]	なし
	//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
	bool CalcItemValues(CHsFuncParser& parser, const CHsIntegralDataArray& info, const double* pSum, double* pValue,
		CHsString& strError)
	{
		const int	nItems	= static_cast<int>(info.GetSize());
		const int	nSteps	= info.StepCount();
		double		dVal	= 0.0;
		CHsString	str;
		for (int i = 0; i < nItems; ++i)
		{
			const CHsIntegralData&	item	= info[i];
			for (int j = 0; j < nSteps; ++j)
			{
				const int64_t	k	= static_cast<int64_t>(j) * nItems + i;
				if (item.m_strFunc.IsEmpty())
				{
					pValue[k] = pSum[k] * item.m_fMulVal + item.m_fAddVal;
					continue;
				}
				// 旧版は %g に丸めた積算値を式に渡す(直すときはここ)
				str = CHsString("VAL=") + HsFormatG(pSum[k]);
				if (parser.Calculate(str, &dVal) != CHsFuncParser::STATEMENT_OK
					|| parser.Calculate(item.m_strFunc, &dVal) != CHsFuncParser::STATEMENT_OK)
				{
					strError = "積分計算中にエラーが発生しました\n" + str;
					return false;
				}
				pValue[k] = dVal;
			}
		}
		return true;
	}
}

//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
// [関数]	HsCalcIntegrate
// [機能]	読み取り線ごとに、統計と積算をして、後処理の式を計算する
// [引数]	data		: 対象のデータ
//			idc			: 積算の定義
//			aPos		: 読み取り線の位置(データ番号)
//			bDelay		: 遅れの補正をするか
//			result		: 結果。Ok 以外では変えない
//			pProgress	: 進捗の通知先。nullptr なら通知しない
//			pError		: 失敗の内容(UTF-8)の格納先。nullptr なら返さない
//			nThreads	: 統計のスレッド数。0 は自動
// [戻値]	Ok、NoData、BadArgument、NoMemory、OutOfRange、FormulaError、Canceled
// [備考]	なし
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
EHsAnalResult HsCalcIntegrate(const CHsDataMF& data, const CHsIntegralDataArray& idc, const CHsInt64Array& aPos, bool bDelay,
	CHsIntegResult& result, IHsProgress* pProgress, CHsString* pError, int nThreads)
{
	// 失敗の内容を入れて、eResult を返す
	const auto	Fail	= [pError](EHsAnalResult eResult, const CHsString& strMessage)
	{
		if (pError)
		{
			*pError = strMessage;
		}
		return eResult;
	};
	// 条件チェック=================================================================================
	if (data.GetChannels() <= 0 || data.GetAbsSteps() <= 0 || !idc.IsValid() || aPos.IsEmpty())
	{
		return Fail(EHsAnalResult::NoData, "");
	}
	if (aPos.GetSize() > MAX_POSITIONS)
	{
		return Fail(EHsAnalResult::BadArgument, "");
	}
	// 定義の位置の換算と、大きさ===================================================================
	CHsIntegralDataArray	info	= idc;
	info.SetPos(data.GetSmpRateHz());

	const int	nNumPos			= static_cast<int>(aPos.GetSize());
	const int	nMulti			= info.m_rngInfo.GetMultiCount();
	const int	nPerPos			= nMulti + 1;
	const int	nItems			= static_cast<int>(info.GetSize());
	const int	nSteps			= info.StepCount();
	const int64_t	nDataSteps	= data.GetSteps();
	const int	nRange0			= info.m_rngInfo.m_naRange[0];
	const int	nDelay0			= info.m_rngInfo.m_naDelay[0];

	// 結果の領域の確保=============================================================================
	CHsIntegResult	work;
	work.m_aItem	= info;
	work.m_straStep	= info.m_straStep;
	const int64_t	nCells	= static_cast<int64_t>(nNumPos) * nSteps * nItems;
	if (nCells > 16 * 1024 * 1024 || !work.m_adValue.SetSize(nCells) || !work.m_adSum.SetSize(nCells)
		|| !work.m_stat.Init(data, static_cast<int64_t>(nNumPos) * nPerPos))
	{
		return Fail(EHsAnalResult::NoMemory, "");
	}
	work.m_nPositions = nNumPos;
	for (int64_t i = 0; i < info.m_naPos.GetSize(); ++i)
	{
		work.m_anStepPos.Add(info.m_naPos[i]);
		work.m_anStepType.Add(info.m_naType[i]);
	}

	// 項目ごとのチャンネルと上下限(TAGがなければ足さない)==========================================
	CHsGroupViews			views;
	CHsArray<HsrIntegItem>	aItem;
	if (!aItem.SetSize(nItems) || !views.Init(data))
	{
		return Fail(EHsAnalResult::NoMemory, "");
	}
	for (int i = 0; i < nItems; ++i)
	{
		const int	nCh	= data.Tag2Index(info[i].m_strTag);
		aItem[i]	= HsrIntegItem{};
		if (nCh >= 0)
		{
			// 共通の時間軸でないグループのチャンネルは、行を1ステップとみなした表で読む
			const CHsDataMF*	pView	= views.Find(nCh);
			aItem[i].data			= pView ? HsRustTable(*pView) : HsRustData(data, nCh);
			aItem[i].channel		= pView ? HsRustChannel(*pView, views.Column(nCh)) : HsRustChannel(data, nCh);
			if (pView)
			{
				aItem[i].rows		= HsRustTimeAxis(data.GetGroup(data.GetChannelGroup(nCh)));
			}
			aItem[i].nUseChannel	= 1;
		}
		aItem[i].fLowLimit		= info[i].m_fLowLimit;
		aItem[i].fHighLimit		= info[i].m_fHighLimit;
		aItem[i].nUseLowLimit	= info[i].m_bUseLowLimit;
		aItem[i].nUseHighLimit	= info[i].m_bUseHighLimit;
	}

	// 読み取り線ごとの計算=========================================================================
	for (int nCnt = 0; nCnt < nNumPos; ++nCnt)
	{
		// 検索範囲の確認---------------------------------------------------------------------------
		const int64_t	nLinePos	= std::clamp<int64_t>(aPos[nCnt], 0, UINT32_MAX);
		// 旧版は遅れ補正の指定にかかわらず GetSteps() で調べる
		const int64_t	nStart		= nLinePos + nDelay0;
		if (nStart + nRange0 >= nDataSteps || nStart < 0)
		{
			return Fail(EHsAnalResult::OutOfRange, "検索範囲がデータ範囲を超えています");
		}
		// 積算する長さ-----------------------------------------------------------------------------
		// ClipData: 長さ 0 は全体。終わりは GetSteps() まで
		const int64_t	nClip	= nRange0 == 0 ? nDataSteps : nRange0;
		const int64_t	nEnd	= std::min(nStart + nClip, nDataSteps);
		const int64_t	nLength	= nEnd - nStart;
		if (nLength < 0)
		{
			return Fail(EHsAnalResult::OutOfRange, "検索範囲がデータ範囲を超えています");
		}

		if (work.m_anStart.Add(nStart) < 0)
		{
			return Fail(EHsAnalResult::NoMemory, "");
		}
		// 統計と積算-------------------------------------------------------------------------------
		const EHsAnalResult	eStat	= CalcLineStat(data, info, work.m_stat, nCnt, nNumPos, nStart, nLength, bDelay,
			pProgress, nThreads, views);
		if (eStat != EHsAnalResult::Ok)
		{
			return Fail(eStat, "");
		}
		double*	pSum	= work.m_adSum.GetData() + static_cast<int64_t>(nCnt) * nSteps * nItems;
		if (!AccumulateLine(info, aItem, nCnt, nNumPos, nStart, nLength, bDelay, pSum, pProgress))
		{
			return Fail(EHsAnalResult::Canceled, "");
		}

		// 後処理。計算器は読み取り線ごとに作るので、式で代入した変数は次の項目に残る---------------
		CHsFuncParser	parser;
		CHsString		strError;
		double*			pValue	= work.m_adValue.GetData() + static_cast<int64_t>(nCnt) * nSteps * nItems;
		if (!SetFormulaVars(parser, data, work.m_stat, static_cast<int64_t>(nCnt) * nPerPos + nMulti, nLength, strError)
			|| !CalcItemValues(parser, info, pSum, pValue, strError))
		{
			return Fail(EHsAnalResult::FormulaError, strError);
		}
	}
	// 結果の受け渡し===============================================================================
	result = std::move(work);
	return EHsAnalResult::Ok;
}
