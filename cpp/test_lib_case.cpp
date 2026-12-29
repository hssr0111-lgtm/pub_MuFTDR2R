//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
//	装置		:	MuFTDR2R 時系列データ表示・解析（試験）
//	ファイル名	:	test_lib_case.cpp
//	目的		:	test_lib_case.h の1ケースの実行。HS_ORIGINAL_CPP を定義すると、元のC++版を呼ぶ
//	作成		:	2026/12/27	渡辺　裕朗
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
#include "test_lib_case.h"

#include <algorithm>
#include <chrono>
#include <cmath>
#include <limits>

#include "lib/HsMath/HsFftSg.h"
#include "lib/HsMeas/HsDataEdit.h"
#include "lib/HsMeas/HsNifsq8.h"
#include "test_case_log.h"

#ifdef HS_ORIGINAL_CPP
#define RunLibCase		RunLibCaseCpp
#define HS_CASE_NAME	".cpp.tmp"
#else
#define HS_CASE_NAME	".rust.tmp"
#endif

namespace
{
	using Clock = std::chrono::steady_clock;

	// 配列の内容を記録する
	template <class TYPE>
	void AddArray(CaseLog& log, const TYPE* p, int64_t nSize)
	{
		const uint8_t*	pByte	= reinterpret_cast<const uint8_t*>(p);
		log.Add(nSize);
		log.aData.insert(log.aData.end(), pByte, pByte + nSize * static_cast<int64_t>(sizeof(TYPE)));
	}

	// データの記録値とチャンネルを記録する
	void AddData(CaseLog& log, const CHsDataMF& data)
	{
		log.Add(data.GetSmpRateHz());
		log.Add(data.GetSteps());
		for (int i = 0; i < data.GetChannels(); ++i)
		{
			log.Add(data.GetChannel(i).GetDataType());
			log.Add(data.GetDelaySteps(i));
			AddArray(log, data.GetChannel(i).GetTagName().GetData(), data.GetChannel(i).GetTagName().GetLength());
		}
		// 周波数の違うグループの表
		for (int g = 0; data.IsGrouped() && g < data.GetGroupCount(); ++g)
		{
			const CHsDataGroup&	group	= data.GetGroup(g);
			log.Add(group.m_dSmpRate);
			log.Add(group.m_nRateType);
			log.Add(group.m_nStartOffset);
			log.Add(group.m_nRows);
			AddArray(log, group.m_abData.GetData(), group.m_abData.GetSize());
		}
		for (int i = 0; data.IsGrouped() && i < data.GetChannels(); ++i)
		{
			log.Add(data.GetChannelGroup(i));
			log.Add(data.GetChannel(i).GetOffsetInStep());
		}
		AddArray(log, data.GetRawData(), data.IsGrouped() ? 0 : data.GetRawSize());
	}

	// FFT を通した結果の非数を、1つの値にそろえる。符号はコンパイラーの選ぶ加算の順で決まるので比べない。
	// 非数の位置と、ほかの値は、すべて比べる
	void ClearNanSign(CHsDataMF& data, const std::string& strTag, CHsFloatArray& afValue)
	{
		const double	NOT		= std::numeric_limits<double>::quiet_NaN();
		const int		nCh		= data.Tag2Index(strTag.c_str());
		bool			bNan	= false;
		for (int64_t i = 0; i < afValue.GetSize(); ++i)
		{
			if (std::isnan(afValue[i]))
			{
				afValue[i]	= std::numeric_limits<float>::quiet_NaN();
				bNan		= true;
			}
		}
		for (int64_t i = 0; bNan && nCh >= 0 && i < data.GetAbsSteps(); ++i)
		{
			if (std::isnan(data.GetData(nCh, i, false)))
			{
				data.SetData(nCh, i, NOT, false);
			}
		}
	}

	// 圧縮して、書いたファイルの内容を記録する
	double Encode(CaseLog& log, const LibCase& c)
	{
		const std::string	strPath	= c.strPath + HS_CASE_NAME;
		CHsFile				file;
		CHsNifsq8Encoder	encoder;
		log.Add(file.OpenWrite(strPath.c_str()));
		const auto	start	= Clock::now();
		log.Add(encoder.Open(file, c.nWords));
		for (size_t i = 0; i + static_cast<size_t>(c.nWords) <= c.awWord.size(); i += static_cast<size_t>(c.nWords))
		{
			log.Add(encoder.EncodeStep(c.awWord.data() + i));
		}
		log.Add(encoder.Close());
		log.Add(file.Close());
		const double	dSec	= std::chrono::duration<double>(Clock::now() - start).count();
		log.Add(file.OpenRead(strPath.c_str()));
		std::vector<uint8_t>	aByte(static_cast<size_t>(file.GetSize()));
		log.Add(file.Read(aByte.data(), static_cast<int64_t>(aByte.size())));
		AddArray(log, aByte.data(), static_cast<int64_t>(aByte.size()));
		return dSec;
	}

	// 終わりか誤りまで復号する
	double Decode(CaseLog& log, const LibCase& c)
	{
		CHsFile				file;
		CHsNifsq8Decoder	decoder;
		log.Add(file.OpenRead(c.strPath.c_str()));
		const auto		start	= Clock::now();
		EHsDecodeResult	eResult	= decoder.Open(file);
		log.Add(eResult);
		const size_t			nWords	= static_cast<size_t>(decoder.GetWordCount());
		std::vector<uint16_t>	aWord(nWords);
		std::vector<uint16_t>	aAll;
		aAll.reserve(c.awWord.size() + nWords);
		while (eResult == EHsDecodeResult::Step)
		{
			eResult = decoder.DecodeStep(aWord.data());
			if (eResult == EHsDecodeResult::Step)
			{
				aAll.insert(aAll.end(), aWord.begin(), aWord.end());
			}
		}
		const double	dSec	= std::chrono::duration<double>(Clock::now() - start).count();
		log.Add(eResult);
		log.Add(decoder.DecodeStep(aWord.data()));
		AddArray(log, aAll.data(), static_cast<int64_t>(aAll.size()));
		return dSec;
	}
}

//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
// [関数]	RunLibCase
// [機能]	計算して、結果と進捗の通知をすべて byte 列にする
// [引数]	data		: 対象のデータ
//			c			: 条件
//			pSeconds	: 計算の時間 [秒] の出力先。nullptr なら返さない
// [戻値]	結果
// [備考]	なし
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
std::vector<uint8_t> RunLibCase(const CHsDataMF& data, const LibCase& c, double* pSeconds)
{
	CaseLog			log;
	CaseProgress	progress(log, c.nCancel);
	IHsProgress*	pProgress	= c.bProgress ? &progress : nullptr;
	auto			start		= Clock::now();
	double			dSec		= -1.0;
	const auto		Stop		= [&] { dSec = std::chrono::duration<double>(Clock::now() - start).count(); };
	switch (c.eCase)
	{
	case ELibCase::Hist:
	{
		CHsHist2DResult	result;
		log.Add(HsCalcHist2D(data, c.x, c.y, c.nStart, c.nEnd, result, pProgress));
		Stop();
		log.Add(result.GetRows());
		log.Add(result.GetColumns());
		for (int i = 0; i < result.GetRows(); ++i)
		{
			for (int j = 0; j < result.GetColumns(); ++j)
			{
				log.Add(result.GetCount(i, j));
			}
		}
		break;
	}
	case ELibCase::Line:
	{
		// 条件が1つなら Alt+A と Alt+V、2つ以上なら Alt+M
		for (int n = 0; n < (c.aCond.GetSize() == 1 ? 2 : 1); ++n)
		{
			CHsInt64Array	aOld;
			for (int64_t nPos : c.anLine)
			{
				aOld.Add(nPos);
			}
			CHsReadLine	lines;
			lines.Assign(std::move(aOld));
			log.Add(c.aCond.GetSize() > 1 ? HsAutoLineSearchMulti(data, c.aCond, c.nStart, c.bDelay, lines, pProgress)
				: n == 0 ? HsAutoLineSearch(data, c.aCond[0], c.nStart, c.bDelay, lines, pProgress)
				: HsAutoLineSearchValue(data, c.aCond[0], c.nStart, c.bDelay, lines, pProgress));
			log.Add(lines.GetSize());
			for (int64_t i = 0; i < lines.GetSize(); ++i)
			{
				log.Add(lines.GetAt(i));
			}
		}
		Stop();
		break;
	}
	case ELibCase::Filter:
	{
		CHsDataMF		work	= data;
		CHsFloatArray	afValue;
		start = Clock::now();
		log.Add(HsApplyFilter(work, c.filter, c.strTag.c_str(), pProgress, &afValue, c.nThreads));
		Stop();
		if (c.filter.eType == EHsFilterType::LowPass || c.filter.eType == EHsFilterType::HighPass
			|| c.filter.eType == EHsFilterType::BandPass)
		{
			ClearNanSign(work, c.strTag, afValue);
		}
		AddArray(log, afValue.GetData(), afValue.GetSize());
		AddData(log, work);
		break;
	}
	case ELibCase::Freq:
	{
		CHsDataMF	work	= data;
		start = Clock::now();
		log.Add(CHsDataEdit::ChangeFreq(work, c.fFreq, pProgress));
		Stop();
		AddData(log, work);
		break;
	}
	case ELibCase::Fft:
	{
		CHsFftWork			work;
		std::vector<float>	afValue	= c.afValue;
		const int			nSize	= static_cast<int>(afValue.size());
		double				dSum	= 0.0;
		for (bool bInverse : { false, true, true })
		{
			// 時間は、表ができた後の、同じデータの繰り返しで計る。短い点数では1回が短すぎるため
			if (pSeconds)
			{
				const std::vector<float>	afKeep	= afValue;
				HsRealFFT(afValue.data(), nSize, bInverse, work);
				for (int n = 0; n < std::max(1, 1048576 / nSize); ++n)
				{
					afValue = afKeep;
					start = Clock::now();
					HsRealFFT(afValue.data(), nSize, bInverse, work);
					dSum += std::chrono::duration<double>(Clock::now() - start).count();
				}
				afValue = afKeep;
			}
			log.Add(HsRealFFT(afValue.data(), nSize, bInverse, work));
			for (float f : afValue)
			{
				// 桁あふれの後の非数は、符号がコンパイラーの選ぶ加算の順で決まるので、1つの値にそろえる
				log.Add(std::isnan(f) ? std::numeric_limits<float>::quiet_NaN() : f);
			}
		}
		dSec = dSum;
		break;
	}
	case ELibCase::Encode:
		dSec = Encode(log, c);
		break;
	case ELibCase::Decode:
		dSec = Decode(log, c);
		break;
	case ELibCase::Count:
		break;
	}
	if (pSeconds)
	{
		*pSeconds = dSec;
	}
	return log.aData;
}
