//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
//	装置		:	MuFTDR2R 時系列データ表示・解析（試験）
//	ファイル名	:	test_rust_compare.cpp
//	目的		:	Rust版の計算を、元のC++版とビット単位で比べる。引数 bench なら速さを比べる。
//					並列の計算と、周波数の違うグループを持つデータも比べる
//	作成		:	2026/12/26	渡辺　裕朗
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
#include <algorithm>
#include <chrono>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <limits>
#include <random>
#include <string>
#include <vector>

#include "core/HsDecimate.h"
#include "test_integ_case.h"
#include "test_lib_case.h"
#include "test_sample.h"
#include "lib/HsMeas/HsNifsq8.h"
#include "lib/base/HsConv.h"
#include "lib/base/HsParallel.h"
#include "test_stat_case.h"

// 元のC++版。core/HsDecimate.cpp を、関数名を変えてビルドしたもの
bool HsDecimateCpp(const CHsDataMF& data, int nCh, int64_t nStart, int64_t nEnd, int nColumns, HsPlotColumn* pOut,
	const CHsDispLimit* pLimit, bool bCorrect, bool bValidRange);

namespace
{
	int64_t	g_nCompared	= 0;	// 比べた列の数
	int64_t	g_nStatCases	= 0;	// 比べた統計のケースの数
	int64_t	g_nIntegCases	= 0;	// 比べた積算のケースの数
	int64_t	g_nIntegOk	= 0;	// そのうち、計算が成功して値まで比べた数
	int64_t	g_anLibCases[static_cast<int>(ELibCase::Count)]	= {};	// 比べたそのほかのケースの数。内容ごと
	int		g_nFail		= 0;	// 失敗の数

	// そのほかの内容の名前。並びは ELibCase と同じ
	constexpr const char*	LIB_NAMES[]	= { "2次元頻度", "線の検索", "フィルター", "周波数変換", "FFT", "圧縮", "復号" };

	//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
	// [関数]	CompareCase
	// [機能]	1ケースを両方に計算させ、結果と進捗の通知が1ビットも違わないことを確かめる
	// [引数]	data	: 対象のデータ
	//			c		: 条件
	//			nCase	: 表示するケースの番号
	// [戻値]	Rust版の結果
	// [備考]	なし
	//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
	std::vector<uint8_t> CompareCase(const CHsDataMF& data, const LibCase& c, int nCase)
	{
		const int					n		= static_cast<int>(c.eCase);
		const std::vector<uint8_t>	aRust	= RunLibCase(data, c);
		const std::vector<uint8_t>	aCpp	= RunLibCaseCpp(data, c);
		++g_anLibCases[n];
		if (aRust != aCpp)
		{
			++g_nFail;
			const size_t	nSize	= std::min(aRust.size(), aCpp.size());
			const size_t	nPos	= std::mismatch(aRust.begin(), aRust.begin() + nSize, aCpp.begin()).first - aRust.begin();
			std::printf("NG %s %s ケース %d 種類 %d 位置 %zu / %zu, %zu\n", LIB_NAMES[n], data.GetFileName().GetData(), nCase,
				static_cast<int>(c.filter.eType), nPos, aRust.size(), aCpp.size());
		}
		return aRust;
	}

	//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
	// [関数]	CompareLib
	// [機能]	2次元頻度、線の検索、フィルター、周波数の変換を、乱数で決めた条件で比べる
	// [引数]	data	: 対象のデータ
	//			nCases	: 内容ごとのケースの数
	//			rand	: 乱数
	// [戻値]	なし
	// [備考]	範囲外の位置、使えない指定、途中の中止、いろいろなスレッド数も混ぜる
	//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
	void CompareLib(const CHsDataMF& data, int nCases, std::mt19937& rand)
	{
		const int	nSteps	= static_cast<int>(data.GetAbsSteps());
		const int	nChMax	= data.GetChannels() - 1;
		const auto	pick	= [&rand](int nLow, int nHigh) { return nLow + static_cast<int>(rand() % static_cast<uint32_t>(nHigh - nLow + 1)); };
		// 実際にある値から閾値を選ぶ。等しい値の扱いも比べるため
		const auto	value	= [&](int nCh) { return data.GetData(nCh, pick(0, nSteps - 1), true); };
		for (int i = 0; i < nCases; ++i)
		{
			LibCase	c;
			c.bProgress	= i % 3 != 0;
			c.nCancel	= i % 12 == 1 ? pick(0, 20) : -1;
			c.nThreads	= pick(0, 5);
			// 2次元頻度----------------------------------------------------------------------------
			c.eCase		= ELibCase::Hist;
			for (HsHist2DAxis* pAxis : { &c.x, &c.y })
			{
				pAxis->nChannel	= pick(i % 20 == 0 ? -1 : 0, nChMax);
				pAxis->dFrom	= value(pAxis->nChannel < 0 ? 0 : pAxis->nChannel);
				pAxis->dTo		= pAxis->dFrom + pick(i % 20 == 1 ? -5 : 1, 400) / 7.0;
				pAxis->nBins	= pick(1, 30);
				if (i % 4 == 1)
				{
					// 範囲の上限と等しい値
					pAxis->dTo = std::max(pAxis->dTo, value(pAxis->nChannel < 0 ? 0 : pAxis->nChannel));
				}
				pAxis->dTick	= i % 4 == 0 ? pick(1, 50) / 9.0 : (pAxis->dTo - pAxis->dFrom) / pAxis->nBins;
			}
			c.nStart	= i % 2 == 0 ? 0 : pick(-5, nSteps + 5);
			c.nEnd		= i % 2 == 0 ? nSteps : pick(-5, nSteps + 5);
			CompareCase(data, c, i);
			// 線の検索-----------------------------------------------------------------------------
			c.eCase		= ELibCase::Line;
			c.bDelay	= i % 2 == 0;
			c.nStart	= i % 5 == 0 ? pick(-5, nSteps + 5) : 0;
			for (int n = i % 3 == 2 ? pick(2, 4) : 1; n > 0; --n)
			{
				HsAutoLineCond	cond;
				cond.nItem		= pick(i % 20 == 0 ? -1 : 0, nChMax);
				cond.nCond		= pick(0, i % 10 == 0 ? 3 : 2);
				cond.dThreshold	= value(cond.nItem < 0 ? 0 : cond.nItem);
				cond.dBand		= pick(0, 200) / 10.0;
				cond.nContinue	= static_cast<uint32_t>(pick(i % 10 == 0 ? 0 : 1, 4));
				cond.nSearchNum	= i % 4 == 0 ? pick(1, 20) : 0;
				cond.bAdd		= pick(0, 1) == 1;
				c.aCond.Add(cond);
			}
			for (int n = pick(0, 30); n > 0; --n)
			{
				c.anLine.push_back(pick(0, nSteps - 1));
			}
			CompareCase(data, c, i);
			// フィルター---------------------------------------------------------------------------
			c.eCase				= ELibCase::Filter;
			c.filter.eType		= static_cast<EHsFilterType>(i % 7);
			c.filter.nChannel	= pick(0, nChMax);
			c.filter.nStart		= i % 2 == 0 ? 0 : pick(0, nSteps - 1);
			c.filter.nEnd		= i % 4 < 2 ? 0 : pick(0, nSteps);
			c.filter.nAvgCount	= i % 11 == 0 ? pick(2, nSteps < 1000 ? nSteps * 2 : 300) : pick(3, 40);
			c.filter.dValue1	= data.GetSmpRateHz() * pick(1, 600) / 1000.0;
			c.filter.dValue2	= data.GetSmpRateHz() * pick(1, 600) / 1000.0;
			// 新しいTAG、別のチャンネル、同じチャンネルに書く
			c.strTag			= i % 3 == 0 ? std::string("NEW_TAG")
				: data.GetChannel(i % 3 == 1 ? pick(0, nChMax) : c.filter.nChannel).GetTagName().GetData();
			CompareCase(data, c, i);
			// 周波数の変換-------------------------------------------------------------------------
			c.eCase		= ELibCase::Freq;
			c.fFreq		= data.GetSmpRateHz() * (i % 5 == 0 ? static_cast<float>(pick(1, 4)) : static_cast<float>(pick(10, 3000)) / 1000.0f);
			CompareCase(data, c, i);
		}
	}

	//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
	// [関数]	CompareFft
	// [機能]	実数FFTを、すべての大きさの分岐を通る点数で比べる
	// [引数]	rand	: 乱数
	// [戻値]	なし
	// [備考]	2の累乗でない点数の失敗と、戻した値が元に近いことも確かめる
	//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
	void CompareFft(std::mt19937& rand)
	{
		CHsDataMF	data;
		for (int nSize : { 0, 1, 2, 3, 4, 8, 12, 16, 32, 64, 128, 256, 512, 1024, 2048, 4096, 8192, 16384, 32768, 65536, 262144, 1048576 })
		{
			for (int nKind = 0; nKind < (nSize > 100000 ? 1 : 4); ++nKind)
			{
				LibCase	c;
				c.eCase = ELibCase::Fft;
				c.afValue.resize(static_cast<size_t>(nSize));
				for (float& f : c.afValue)
				{
					const int	n	= static_cast<int>(rand() % 2000001) - 1000000;
					f = nKind == 0 ? static_cast<float>(n) / 977.0f : nKind == 1 ? static_cast<float>(n % 3)
						: nKind == 2 ? static_cast<float>(n) * 1.0e-41f : static_cast<float>(n) * 1.0e28f;
				}
				CompareCase(data, c, nSize);
			}
		}
	}

	//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
	// [関数]	CompareCodec
	// [機能]	圧縮と復号を、変わり方の違う語の列で比べる。壊したデータと途中で切れたデータの復号も比べる
	// [引数]	nCases	: ケースの数
	//			strTemp	: 一時ファイルの名前の先頭
	//			rand	: 乱数
	// [戻値]	なし
	// [備考]	復号した語が元と同じことも確かめる
	//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
	void CompareCodec(int nCases, const std::string& strTemp, std::mt19937& rand)
	{
		CHsDataMF	data;
		for (int i = 0; i < nCases; ++i)
		{
			LibCase	c;
			c.eCase		= ELibCase::Encode;
			c.strPath	= strTemp;
			c.nWords	= i % 9 == 0 ? 2048 : i % 17 == 0 ? 2049 : 1 + static_cast<int>(rand() % 40);
			c.awWord.resize(static_cast<size_t>(c.nWords) * (rand() % (i % 9 == 0 ? 60 : 4000)));
			// 差分の大きさを途中で変えて、すべての木と、16bit をそのまま書く場合を通す
			const size_t	nWords	= static_cast<size_t>(c.nWords);
			for (size_t n = 0; n < c.awWord.size(); ++n)
			{
				const uint32_t	dwBits	= 1 + static_cast<uint32_t>(n / (nWords * 100) + n % nWords + static_cast<size_t>(i)) % 16;
				const uint32_t	dwPrev	= n < nWords ? 0u : c.awWord[n - nWords];
				const uint32_t	dwPrev2	= n < 2 * nWords ? dwPrev : c.awWord[n - 2 * nWords];
				const uint32_t	dwNoise	= (rand() & ((1u << dwBits) - 1)) - (1u << (dwBits - 1));
				c.awWord[n] = static_cast<uint16_t>((n % 3 == 0 ? dwPrev : 2 * dwPrev - dwPrev2) + dwNoise);
				if (rand() % 50 == 0)
				{
					// 差分の端の値
					const uint32_t	EDGES[]	= { 32767, 32768, 32769, 0 };
					c.awWord[n] = static_cast<uint16_t>(dwPrev + EDGES[rand() % 4]);
				}
			}
			CompareCase(data, c, i);
			if (c.nWords > CHsNifsq8Encoder::MAX_WORDS)
			{
				continue;
			}
			// 書いたファイルの復号。元の語に戻ることも確かめる-------------------------------------
			c.eCase		= ELibCase::Decode;
			c.strPath	= strTemp + ".rust.tmp";
			const std::vector<uint8_t>	aResult	= CompareCase(data, c, i);
			const size_t				nBytes	= c.awWord.size() * sizeof(uint16_t);
			if (aResult.size() < nBytes || std::memcmp(aResult.data() + aResult.size() - nBytes, c.awWord.data(), nBytes) != 0)
			{
				++g_nFail;
				std::printf("NG 復号した語が元と違う ケース %d\n", i);
			}
			// 語の byte の逆順、壊したデータ、途中で切れたデータ-----------------------------------
			CHsFile	file;
			if (!file.OpenRead(c.strPath.c_str()))
			{
				++g_nFail;
				continue;
			}
			std::vector<uint8_t>	aByte(static_cast<size_t>(file.GetSize()));
			file.Read(aByte.data(), static_cast<int64_t>(aByte.size()));
			file.Close();
			c.strPath	= strTemp + ".bad.tmp";
			for (int nKind = 0; nKind < 3; ++nKind)
			{
				std::vector<uint8_t>	aBad	= aByte;
				if (nKind == 0)
				{
					for (size_t n = 0; n + 1 < aBad.size(); n += 2)
					{
						std::swap(aBad[n], aBad[n + 1]);
					}
				}
				else if (nKind == 1)
				{
					for (int n = 0; n < 3; ++n)
					{
						aBad[8 + rand() % (aBad.size() - 8)] ^= static_cast<uint8_t>(1u << (rand() % 8));
					}
				}
				else
				{
					aBad.resize(rand() % aBad.size());
				}
				if (!file.OpenWrite(c.strPath.c_str()) || file.Write(aBad.data(), static_cast<int64_t>(aBad.size())) != static_cast<int64_t>(aBad.size())
					|| !file.Close())
				{
					++g_nFail;
				}
				CompareCase(data, c, i);
			}
		}
		for (const char* psz : { ".rust.tmp", ".cpp.tmp", ".bad.tmp" })
		{
			std::remove((strTemp + psz).c_str());
		}
	}

	//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
	// [関数]	MeasurePair
	// [機能]	元のC++版とRust版の時間を交互に計り、中央値を表示する
	// [引数]	strName	: 項目の名前
	//			nRepeat	: 計る回数
	//			func	: double(bool bRust)。1回計って時間 [秒] を返す。失敗は負
	// [戻値]	なし
	// [備考]	なし
	//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
	template <class FUNC>
	void MeasurePair(const std::string& strName, int nRepeat, FUNC func)
	{
		std::vector<double>	aSec[2];		// 0:C++  1:Rust
		for (int r = 0; r < nRepeat * 2; ++r)
		{
			aSec[r % 2].push_back(func(r % 2 != 0));
		}
		for (auto& a : aSec)
		{
			std::sort(a.begin(), a.end());
			if (a[0] < 0.0)
			{
				++g_nFail;
				std::printf("NG %s の計測に失敗\n", strName.c_str());
				return;
			}
		}
		const size_t	nMid	= static_cast<size_t>(nRepeat / 2);
		std::printf("  %s: C++ %.3f ms, Rust %.3f ms (%.2f倍の時間)\n", strName.c_str(), aSec[0][nMid] * 1000.0,
			aSec[1][nMid] * 1000.0, aSec[1][nMid] / aSec[0][nMid]);
	}

	//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
	// [関数]	BenchLib
	// [機能]	そのほかの計算の時間を、交互に計測して表示する
	// [引数]	data		: 対象のデータ
	//			strFilter	: 計測する項目の名前の一部。空ならすべて
	// [戻値]	なし
	// [備考]	7回の中央値。フィルターは、1スレッドと自動の両方で計る
	//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
	void BenchLib(const CHsDataMF& data, const std::string& strFilter)
	{
		constexpr int	REPEAT	= 7;
		LibCase			c;
		const auto		Measure	= [&](const char* pszName)
		{
			// 復号の前には圧縮が要る
			if (std::string(pszName).find(strFilter) == std::string::npos && c.eCase != ELibCase::Encode)
			{
				return;
			}
			for (int nThreads : { 1, 0 })
			{
				if (nThreads == 0 && c.eCase != ELibCase::Filter)
				{
					break;
				}
				c.nThreads = nThreads;
				MeasurePair(std::string(pszName) + (nThreads == 0 ? " 並列" : ""), REPEAT, [&](bool bRust)
				{
					double	dSec	= 0.0;
					(bRust ? &RunLibCase : &RunLibCaseCpp)(data, c, &dSec);
					return dSec;
				});
			}
		};
		// 接点でないチャンネルを2つ選ぶ------------------------------------------------------------
		std::vector<int>	anCh;
		for (int i = 0; i < data.GetChannels(); ++i)
		{
			if (!data.GetChannel(i).IsBitData())
			{
				anCh.push_back(i);
			}
		}
		if (anCh.size() < 2)
		{
			++g_nFail;
			return;
		}
		// 周波数の違うグループがあれば、共通の時間軸でないチャンネルを先に使う。2つ目は、ほかのグループ
		if (data.IsGrouped())
		{
			std::stable_partition(anCh.begin(), anCh.end(), [&](int nCh) { return !data.IsCommonAxisChannel(nCh); });
			const int	nGroup	= data.GetChannelGroup(anCh[0]);
			std::stable_partition(anCh.begin() + 1, anCh.end(), [&](int nCh) { return data.GetChannelGroup(nCh) != nGroup; });
		}
		c.x			= { anCh[0], -100.0, 100.0, 2.0, 100 };
		c.y			= { anCh[1], -100.0, 100.0, 2.0, 100 };
		c.nEnd		= data.GetAbsSteps();
		Measure("2次元頻度");
		c.eCase		= ELibCase::Line;
		HsAutoLineCond	cond;
		cond.nItem		= anCh[0];
		cond.dThreshold	= data.GetData(anCh[0], data.GetSteps() / 2, true);
		cond.dBand		= 1.0;
		c.aCond.Add(cond);
		Measure("線の検索");
		c.eCase				= ELibCase::Filter;
		c.strTag			= "NEW_TAG";
		c.filter.nChannel	= anCh[0];
		c.filter.dValue1	= data.GetSmpRateHz() / 10.0;
		c.filter.dValue2	= data.GetSmpRateHz() / 5.0;
		constexpr const char*	NAMES[]	= { "移動平均", "中央値", "ローパス", "ハイパス", "バンドパス", "微分", "積分" };
		for (int nCount : { 3, 51 })
		{
			c.filter.nAvgCount	= nCount;
			for (int i = 0; i < (nCount == 3 ? 7 : 2); ++i)
			{
				c.filter.eType = static_cast<EHsFilterType>(i);
				Measure((std::string(NAMES[i]) + (i < 2 ? " " + std::to_string(nCount) + "点" : std::string())).c_str());
			}
		}
		c.eCase		= ELibCase::Freq;
		c.fFreq		= data.GetSmpRateHz() * 0.7f;
		Measure("周波数変換");
		if (data.IsGrouped())
		{
			return;
		}
		// 記録値を語の列とみなして圧縮する---------------------------------------------------------
		c.eCase		= ELibCase::Encode;
		c.nWords	= static_cast<int>(data.GetStepSize() / 2);
		c.awWord.resize(static_cast<size_t>(c.nWords) * static_cast<size_t>(data.GetAbsSteps()));
		for (int64_t i = 0; i < data.GetAbsSteps(); ++i)
		{
			std::memcpy(c.awWord.data() + i * c.nWords, data.GetRawData() + i * data.GetStepSize(), static_cast<size_t>(c.nWords) * 2);
		}
		c.strPath	= std::string(HS_WORK_DIR) + "/compare_bench";
		Measure("圧縮");
		c.eCase		= ELibCase::Decode;
		c.strPath	+= ".rust.tmp";
		Measure("復号");
		std::remove(c.strPath.c_str());
		std::remove((std::string(HS_WORK_DIR) + "/compare_bench.cpp.tmp").c_str());
		c.eCase		= ELibCase::Fft;
		for (int nSize : { 1024, 65536, 1048576 })
		{
			c.afValue.resize(static_cast<size_t>(nSize));
			for (int i = 0; i < nSize; ++i)
			{
				c.afValue[static_cast<size_t>(i)] = static_cast<float>(i * 7919 % 10007) / 100.0f;
			}
			Measure(("FFT " + std::to_string(nSize) + "点").c_str());
		}
	}

	//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
	// [関数]	CompareStat
	// [機能]	統計を、乱数で決めた区間と条件で両方に計算させ、結果と進捗の通知が1ビットも違わないことを確かめる
	// [引数]	data	: 対象のデータ
	//			nCases	: ケースの数
	//			nMax	: 1区間の点数の最大
	//			rand	: 乱数
	// [戻値]	なし
	// [備考]	範囲外の位置、負の点数、途中の中止、いろいろなスレッド数も混ぜる
	//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
	void CompareStat(const CHsDataMF& data, int nCases, int nMax, std::mt19937& rand)
	{
		const int	nSteps	= static_cast<int>(data.GetAbsSteps());
		const auto	pick	= [&rand](int nLow, int nHigh) { return nLow + static_cast<int>(rand() % static_cast<uint32_t>(nHigh - nLow + 1)); };
		for (int i = 0; i < nCases; ++i)
		{
			StatCase	c;
			c.bDelay	= i % 2 == 0;
			c.bProgress	= i % 3 != 0;
			c.nCancel	= i % 6 == 1 ? pick(0, 300) : -1;
			c.nThreads	= pick(0, 5);
			for (int n = pick(2, 7); n > 0; --n)
			{
				c.anPos.push_back(pick(-5, nSteps + 5));
			}
			if (i % 4 != 0)
			{
				std::sort(c.anPos.begin(), c.anPos.end());
			}
			if (i % 16 == 0)
			{
				c.anPos.push_back(INT64_MAX);
				c.anPos.push_back(INT64_MIN);
			}
			c.nOffset	= pick(-10, 10);
			c.nRange	= i % 10 == 0 ? pick(-2, 2) : pick(1, nMax);
			// 直接渡す位置には、足し算があふれるほど大きい値も混ぜる
			c.nDirect	= i % 16 == 0 ? INT64_MAX - pick(0, nMax) : i % 16 == 8 ? INT64_MIN + pick(0, nMax) : pick(-nSteps / 2 - 5, nSteps + 5);
			// 複数区間。0 はデータ番号、ほかは秒か分
			c.multi.m_nRangeType	= i % 3 == 0 ? -1 : i % 3 == 1 ? HS_TMD_TIME_SEC : HS_TMD_TIME_MSEC;
			if (!c.multi.SetMultiCount(pick(0, 4)))
			{
				++g_nFail;
			}
			for (int64_t n = 0; n < c.multi.m_daDelay.GetSize(); ++n)
			{
				c.multi.m_daDelay[n] = pick(-3, 20) * (c.multi.m_nRangeType == HS_TMD_TIME_MSEC ? 100.0 : 1.0);
				c.multi.m_daRange[n] = pick(0, 30) * (c.multi.m_nRangeType == HS_TMD_TIME_MSEC ? 100.0 : 1.0);
			}
			++g_nStatCases;
			if (RunStatCase(data, c) != RunStatCaseCpp(data, c))
			{
				++g_nFail;
				std::printf("NG 統計 %s ケース %d\n", data.GetFileName().GetData(), i);
			}
		}
	}

	//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
	// [関数]	CompareInteg
	// [機能]	積算を、乱数で決めた定義と読み取り線で両方に計算させ、結果と進捗の通知が1ビットも違わないことを確かめる
	// [引数]	data	: 対象のデータ
	//			nCases	: ケースの数
	//			nMax	: 積算の長さの最大
	//			rand	: 乱数
	// [戻値]	なし
	// [備考]	ないTAG、上下限、式とその失敗、増える順でない区分、範囲外の線、途中の中止、
	//			いろいろなスレッド数も混ぜる
	//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
	void CompareInteg(const CHsDataMF& data, int nCases, int nMax, std::mt19937& rand)
	{
		static constexpr const char*	FUNCS[]	= { "", "", "", "VAL/Sys_Steps*2", "X1=VAL+1", "VAL*Sys_SmpRateHz", "VAL+(" };
		const int	nSteps	= static_cast<int>(data.GetSteps());
		const auto	pick	= [&rand](int nLow, int nHigh) { return nLow + static_cast<int>(rand() % static_cast<uint32_t>(nHigh - nLow + 1)); };
		for (int i = 0; i < nCases; ++i)
		{
			IntegCase	c;
			c.bDelay	= i % 2 == 0;
			c.bProgress	= i % 3 != 0;
			c.nCancel	= i % 12 == 1 ? pick(0, 300) : -1;
			c.nThreads	= pick(0, 5);
			// 積算の範囲。長さ 0 は全体------------------------------------------------------------
			CHsCalcRangeInfo&	range	= c.idc.m_rngInfo;
			range.m_nRangeType	= i % 4 == 3 ? HS_TMD_TIME_SEC : -1;
			const double	dRate	= range.m_nRangeType == HS_TMD_TIME_SEC ? data.GetSmpRateHz() : 1.0;
			if (!range.SetMultiCount(pick(0, 3)))
			{
				++g_nFail;
			}
			const int	nLength	= i % 7 == 0 ? 0 : pick(1, std::clamp(nSteps - 1, 1, nMax));
			range.m_daRange[0]	= nLength / dRate;
			range.m_daDelay[0]	= pick(0, 5) / dRate;
			for (int64_t n = 1; n < range.m_daRange.GetSize(); ++n)
			{
				range.m_daDelay[n] = pick(-3, 20) / dRate;
				range.m_daRange[n] = pick(0, 30) / dRate;
			}
			// 項目---------------------------------------------------------------------------------
			for (int n = pick(1, 6); n > 0; --n)
			{
				CHsIntegralData	item;
				const int		nCh	= pick(0, data.GetChannels() - 1);
				item.m_strTag			= n == 6 ? CHsString("NO_SUCH_TAG") : CHsString(data.GetChannel(nCh).GetTagName());
				item.m_strFunc			= FUNCS[rand() % (i % 8 == 5 ? 7 : 6)];
				item.m_fMulVal			= static_cast<float>(pick(-300, 300)) / 100.0f;
				item.m_fAddVal			= static_cast<float>(pick(-300, 300)) / 100.0f;
				item.m_bUseLowLimit		= pick(0, 1) == 1;
				item.m_bUseHighLimit	= pick(0, 1) == 1;
				item.m_fLowLimit		= static_cast<float>(pick(-500, 500)) / 10.0f;
				item.m_fHighLimit		= static_cast<float>(pick(-500, 500)) / 10.0f;
				c.idc.Add(item);
			}
			// 区分。区分の名前がなければ総計だけ---------------------------------------------------
			const int	nParts	= i % 5 == 0 ? 0 : pick(1, 4);
			c.idc.m_straStep.Add("総計");
			for (int n = 0; n < nParts; ++n)
			{
				c.idc.m_straStep.Add("区分");
			}
			int	nPos	= pick(0, 3);
			for (int n = pick(1, 8); n > 0; --n)
			{
				c.idc.m_naPos.Add(nPos);
				c.idc.m_daPos.Add(nPos / dRate);
				c.idc.m_naType.Add(nParts > 0 ? pick(0, nParts - 1) : 0);
				nPos = i % 9 == 0 ? pick(0, nLength + 5) : nPos + pick(1, std::max(nLength / 4, 1));
			}
			// 読み取り線。たまに範囲の外も混ぜる---------------------------------------------------
			for (int n = pick(1, 3); n > 0; --n)
			{
				c.anPos.push_back(pick(0, std::max(nSteps - nLength - 6, 0)));
			}
			if (i % 10 == 9)
			{
				c.anPos.push_back(pick(-5, nSteps + 5));
			}
			++g_nIntegCases;
			EHsAnalResult	eRust	= EHsAnalResult::Ok;
			EHsAnalResult	eCpp	= EHsAnalResult::Ok;
			if (RunIntegCase(data, c, eRust) != RunIntegCaseCpp(data, c, eCpp))
			{
				++g_nFail;
				std::printf("NG 積算 %s ケース %d 結果 %d %d\n", data.GetFileName().GetData(), i, static_cast<int>(eRust),
					static_cast<int>(eCpp));
			}
			g_nIntegOk += eRust == EHsAnalResult::Ok;
		}
	}

	//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
	// [関数]	Compare
	// [機能]	同じ引数で両方を呼び、戻値と出力が1ビットも違わないことを確かめる
	// [引数]	HsDecimate と同じ。出力先は内部で用意する
	// [戻値]	なし
	// [備考]	失敗のときに出力を変えないことも、同じ値で埋めておくことで確かめる
	//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
	void Compare(const CHsDataMF& data, int nCh, int64_t nStart, int64_t nEnd, int nColumns, const CHsDispLimit* pLimit,
		bool bCorrect, bool bValidRange)
	{
		const HsPlotColumn			fill	= { 1.0, 2.0, 3.0, -1 };
		const size_t				nSize	= static_cast<size_t>(std::max(nColumns, 1));
		std::vector<HsPlotColumn>	aRust(nSize, fill);
		std::vector<HsPlotColumn>	aCpp(nSize, fill);
		const bool	bRust	= HsDecimate(data, nCh, nStart, nEnd, nColumns, aRust.data(), pLimit, bCorrect, bValidRange);
		const bool	bCpp	= HsDecimateCpp(data, nCh, nStart, nEnd, nColumns, aCpp.data(), pLimit, bCorrect, bValidRange);
		g_nCompared += nColumns;
		if (bRust != bCpp || std::memcmp(aRust.data(), aCpp.data(), nSize * sizeof(HsPlotColumn)) != 0)
		{
			++g_nFail;
			std::printf("NG ch %d type %d [%lld,%lld) 列 %d 制限 %d 補正 %d 有効範囲 %d\n", nCh, data.GetChannel(nCh).GetDataType(),
				static_cast<long long>(nStart), static_cast<long long>(nEnd), nColumns, pLimit ? pLimit->m_nCond : -1, bCorrect, bValidRange);
		}
	}

	//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
	// [関数]	CompareColumns
	// [機能]	間引きを、全チャンネルで、表示制限、補正、有効範囲、列の数、範囲を変えて比べる
	// [引数]	data		: 対象のデータ
	//			strPrefix	: TAGの番号の前の文字
	//			rand		: 乱数
	// [戻値]	なし
	// [備考]	制限は、なし(-1)と各条件。9 は知らない番号
	//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
	void CompareColumns(const CHsDataMF& data, const std::string& strPrefix, std::mt19937& rand)
	{
		const int		n		= static_cast<int>(data.GetSteps());
		const uint32_t	dwRange	= static_cast<uint32_t>(data.GetAbsSteps()) + 10;
		for (int nCh = 0; nCh < data.GetChannels(); ++nCh)
		{
			for (int nCond : { -1, 0, 1, 2, 3, 4, 9 })
			{
				CHsDispLimit	limit;
				limit.m_bEnable		= true;
				limit.m_strTag		= (strPrefix + (nCh % 2 == 0 ? "0" : "6")).c_str();
				limit.m_nCond		= nCond;
				limit.m_dThreshold	= nCond == 0 ? 0.25 : 10.0;
				const CHsDispLimit*	pLimit	= nCond < 0 ? nullptr : &limit;
				for (int nFlag = 0; nFlag < 4; ++nFlag)
				{
					const bool	bCorrect	= (nFlag & 1) != 0;
					const bool	bValid		= (nFlag & 2) != 0;
					for (int nColumns : { 0, 1, 3, 64, n, 2 * n + 3 })
					{
						Compare(data, nCh, 0, n, nColumns, pLimit, bCorrect, bValid);
					}
					for (int i = 0; i < 4; ++i)
					{
						// 範囲の外も混ぜる
						const int	nStart	= static_cast<int>(rand() % dwRange) - 5;
						const int	nEnd	= static_cast<int>(rand() % dwRange) - 5;
						Compare(data, nCh, nStart, nEnd, 1 + static_cast<int>(rand() % 50), pLimit, bCorrect, bValid);
					}
				}
			}
		}
	}

	//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
	// [関数]	CompareRandom
	// [機能]	全部の型を持つ乱数のデータで、遅れ、有効範囲、表示制限、範囲を変えて比べる
	// [引数]	nPart	: 受け持つ組の番号。0 から
	//			nParts	: 組の数。遅れと有効範囲の組合せを、この数に分ける
	// [戻値]	なし
	// [備考]	なし
	//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
	void CompareRandom(int nPart, int nParts)
	{
		// データ型、大きさ、語を共有するチャンネル数
		static constexpr int	TYPES[][3]	=
		{
			{ HS_TMD_TYPE_U8, 1, 1 },		{ HS_TMD_TYPE_S8, 1, 1 },		{ HS_TMD_TYPE_U16, 2, 1 },
			{ HS_TMD_TYPE_S16, 2, 1 },		{ HS_TMD_TYPE_U32, 4, 1 },		{ HS_TMD_TYPE_S32, 4, 1 },
			{ HS_TMD_TYPE_R32, 4, 1 },		{ HS_TMD_TYPE_R64, 8, 1 },		{ HS_TMD_TYPE_TIME, 4, 1 },
			{ HS_TMD_TYPE_TIME2, 8, 1 },	{ HS_TMD_TYPE_B8, 1, 8 },		{ HS_TMD_TYPE_B16, 2, 16 },
			{ HS_TMD_TYPE_B32, 4, 32 },
		};
		// 遅れ [秒]。サンプリングは 10Hz なので、0.1 秒が1ステップ。最後は使える範囲がない
		static constexpr float	DELAYS[][3]	=
		{
			{ 0.0f, 0.0f, 0.0f },	{ 0.0f, 0.3f, 1.7f },		{ 0.0f, -0.3f, -1.7f },
			{ 2.0f, -3.0f, 0.1f },	{ 12.0f, -12.0f, 0.0f },	{ 20.0f, -20.0f, 0.0f },
		};
		static constexpr float	SLOPES[]	= { 1.0f, -0.37f, 0.001f };
		constexpr int			STEPS		= 257;

		int	nCombi	= 0;
		for (const auto& delay : DELAYS)
		{
			for (bool bNarrow : { false, true })
			{
				// 分け方で内容が変わらないように、乱数の種は組合せごとに決める
				std::mt19937	rand(20261226u + static_cast<uint32_t>(nCombi));
				if (nCombi++ % nParts != nPart)
				{
					continue;
				}
				// チャンネルを並べる---------------------------------------------------------------
				std::vector<HSS_TMD_DATAINFO>	aInfo;
				uint32_t						dwStepSize	= 0;
				for (const auto& type : TYPES)
				{
					for (int j = 0; j < type[2]; ++j)
					{
						const size_t		n		= aInfo.size();
						HSS_TMD_DATAINFO	info	= {};
						std::snprintf(info.szTagName, sizeof(info.szTagName), "T%d", static_cast<int>(n));
						info.cDataType	= static_cast<int8_t>(type[0]);
						info.fSlope		= SLOPES[n % 3];
						info.fOffset	= 0.25f;
						info.fMax		= 1.0f;
						info.fFull		= 1.0f;
						info.cDigit		= -1;
						info.fDelay		= delay[n % 3];
						info.fMinLimit	= bNarrow ? -20.0f : 0.0f;
						info.fMaxLimit	= bNarrow ? 40.0f : 0.0f;
						aInfo.push_back(info);
					}
					dwStepSize += static_cast<uint32_t>(type[1]);
				}
				// 記録値。14byte目からの R32 と 18byte目からの R64 には、±0、非数、無限大も入れる--
				std::vector<uint8_t>	aData(static_cast<size_t>(dwStepSize) * STEPS);
				for (uint8_t& b : aData)
				{
					b = static_cast<uint8_t>(rand());
				}
				const double	INF			= std::numeric_limits<double>::infinity();
				const double	aSpecial[]	= { 0.0, -0.0, INF, -INF, std::numeric_limits<double>::quiet_NaN() };
				for (int s = 0; s < STEPS; ++s)
				{
					const double	d	= s % 3 == 0 ? aSpecial[rand() % 5] : static_cast<double>(rand() % 20001) / 100.0 - 100.0;
					const float		f	= static_cast<float>(d);
					uint8_t*		p	= aData.data() + static_cast<size_t>(dwStepSize) * static_cast<size_t>(s);
					std::memcpy(p + 14, &f, sizeof(f));
					std::memcpy(p + 18, &d, sizeof(d));
				}
				// メモリー上でTMDにして読み込む----------------------------------------------------
				HSS_TMD_HEADER	header	= {};
				std::memcpy(header.szMagic, HS_TMD_MAGIC_MK1, HS_TMD_MAGIC_LEN);
				header.fSmpRate		= 10.0f;
				header.cSmpRateType	= HS_TMD_TIME_SEC;
				header.dwStepSize	= dwStepSize;
				header.dwStepNum	= STEPS;
				header.dwChNum		= static_cast<uint32_t>(aInfo.size());
				std::vector<uint8_t>	aImage(sizeof(header) + aInfo.size() * sizeof(aInfo[0]) + aData.size());
				std::memcpy(aImage.data(), &header, sizeof(header));
				std::memcpy(aImage.data() + sizeof(header), aInfo.data(), aInfo.size() * sizeof(aInfo[0]));
				std::memcpy(aImage.data() + aImage.size() - aData.size(), aData.data(), aData.size());
				CHsDataMF	data;
				if (data.LoadImage(aImage.data(), static_cast<int64_t>(aImage.size()), "random.tmd") != EHsLoadResult::Ok)
				{
					++g_nFail;
					std::printf("NG 乱数のデータの読込みに失敗\n");
					return;
				}
				// 全チャンネルを、条件を変えて比べる。制限は、なし(-1)と各条件。9 は知らない番号---
				CompareStat(data, 300, 2 * STEPS, rand);
				std::mt19937	randInteg(20261227u + static_cast<uint32_t>(nCombi));
				CompareInteg(data, 400, STEPS, randInteg);
				CompareLib(data, 600, randInteg);
				CompareColumns(data, "T", rand);
			}
		}
	}

	//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
	// [関数]	CompareGroups
	// [機能]	周波数の違うグループを持つデータと、並列に分かれる長さのデータで、すべての計算を比べる
	// [引数]	nPart	: 受け持つ組の番号。0 から
	//			nParts	: 組の数。データをこの数に分ける
	// [戻値]	なし
	// [備考]	割り切れない比、ずれ、共通の時間軸のグループが2つ、時間の単位が違うグループを含む
	//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
	void CompareGroups(int nPart, int nParts)
	{
		const std::vector<SampleSpec>	aSpec	=
		{
			{ { { 100, HS_TMD_TIME_SEC, 0 }, { 20, HS_TMD_TIME_SEC, 0 } }, 1000 },
			{ { { 100, HS_TMD_TIME_SEC, 0 }, { 40, HS_TMD_TIME_SEC, 3'300'000 } }, 999 },
			{ { { 40, HS_TMD_TIME_SEC, -17'000'000 }, { 100, HS_TMD_TIME_SEC, 0 } }, 1001 },
			{ { { 3, HS_TMD_TIME_SEC, -100'000'000 }, { 7, HS_TMD_TIME_SEC, 0 } }, 500 },
			{ { { 100, HS_TMD_TIME_SEC, -5'000'000 }, { 100, HS_TMD_TIME_SEC, 0 }, { 33, HS_TMD_TIME_SEC, 0 },
				{ 1, HS_TMD_TIME_SEC, -999'999'999 } }, 1234 },
			{ { { 50, HS_TMD_TIME_SEC, 0 }, { 50, HS_TMD_TIME_SEC, 0 }, { 25, HS_TMD_TIME_SEC, 0 } }, 600 },
			{ { { 1, HS_TMD_TIME_MIN, -12'345'678'901 }, { 10, HS_TMD_TIME_SEC, 0 } }, 3000 },
			// 複数のスレッドに分かれる長さ。1つ目はグループがない
			{ {}, 140'000 },
			{ { { 100, HS_TMD_TIME_SEC, 0 }, { 40, HS_TMD_TIME_SEC, 3'300'000 }, { 20, HS_TMD_TIME_SEC, 0 } }, 140'000 },
		};
		const std::string	strDir	= std::string(HS_WORK_DIR) + "/compare_sample_" + std::to_string(nPart);
		int					nCombi	= 0;
		for (const SampleSpec& spec : aSpec)
		{
			for (int nKind = 0; nKind < 4; ++nKind)
			{
				const bool	bDelay	= (nKind & 1) != 0;
				const int	nShift	= nKind / 2;
				const bool	bLong	= spec.nSteps > 100'000;
				// 長いデータは、遅れとずらしの組合せを半分にする
				if (nCombi++ % nParts != nPart || (bLong && bDelay != (nShift != 0)))
				{
					continue;
				}
				CHsDataMF	data;
				if (!MakeSample(data, spec, bDelay, nShift, strDir) || data.IsGrouped() == spec.aGroup.empty())
				{
					++g_nFail;
					std::printf("NG グループのデータを作れない %d\n", nCombi);
					continue;
				}
				std::mt19937	rand(20261229u + static_cast<uint32_t>(nCombi));
				CompareStat(data, bLong ? 6 : 90, bLong ? 40'000 : 1500, rand);
				CompareInteg(data, bLong ? 8 : 120, 40'000, rand);
				CompareLib(data, bLong ? 14 : 210, rand);
				if (!bLong)
				{
					CompareColumns(data, "C", rand);
					continue;
				}
				for (int nCh = 0; nCh < data.GetChannels(); ++nCh)
				{
					for (int nColumns : { 1, 777, 1920 })
					{
						Compare(data, nCh, 0, data.GetSteps(), nColumns, nullptr, true, true);
					}
				}
			}
		}
	}

	//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
	// [関数]	CompareFile
	// [機能]	実ファイルで比べる。間引きは全チャンネルを、画面の幅を想定した列の数で比べる
	// [引数]	strPath	: TMDファイル(UTF-8)
	//			nPart	: 受け持つ内容。0:間引きと統計、1と2:積算の半分ずつ、3:そのほか
	// [戻値]	なし
	// [備考]	ファイルがなければ、省略したことを表示する
	//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
	void CompareFile(const std::string& strPath, int nPart)
	{
		CHsDataMF	data;
		if (data.Load(strPath.c_str()) != EHsLoadResult::Ok)
		{
			std::printf("省略(読めない): %s\n", strPath.c_str());
			return;
		}
		const int64_t	nSteps	= data.GetSteps();
		std::printf("照合: %s  %d ch, %lld steps\n", strPath.c_str(), data.GetChannels(), static_cast<long long>(nSteps));
		std::mt19937	rand(1u + static_cast<uint32_t>(nPart));
		if (nPart == 3)
		{
			CompareLib(data, 14, rand);
			return;
		}
		if (nPart != 0)
		{
			CompareInteg(data, 30, 20000, rand);
			return;
		}
		CompareStat(data, 6, 5000, rand);
		for (int nCh = 0; nCh < data.GetChannels(); ++nCh)
		{
			for (int nColumns : { 1, 777, 1920 })
			{
				Compare(data, nCh, 0, nSteps, nColumns, nullptr, true, true);
			}
			Compare(data, nCh, nSteps / 3, nSteps / 2, 1920, nullptr, true, false);
		}
	}

	//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
	// [関数]	Bench
	// [機能]	実ファイルの全チャンネル・全範囲を1920列に間引く時間を、交互に計測して表示する
	// [引数]	strPath		: TMDファイル(UTF-8)。sample なら作ったデータ
	//			strFilter	: 計測する項目の名前の一部。空ならすべて
	// [戻値]	なし
	// [備考]	11回の中央値
	//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
	void Bench(const std::string& strPath, const std::string& strFilter)
	{
		constexpr int	COLUMNS	= 1920;
		constexpr int	REPEAT	= 11;
		CHsDataMF		data;
		// sample は、周波数の違うグループを持つ長いデータ。チャンネルが少ないので、表の写しより計算の時間が多い
		const SampleSpec	sample	= { { { 100, HS_TMD_TIME_SEC, 0 }, { 40, HS_TMD_TIME_SEC, 3'300'000 }, { 20, HS_TMD_TIME_SEC, 0 } }, 4'000'000 };
		if (strPath == "sample" ? !MakeSample(data, sample, false, 0, std::string(HS_WORK_DIR) + "/compare_bench_sample")
			: data.Load(strPath.c_str()) != EHsLoadResult::Ok)
		{
			std::printf("省略(読めない): %s\n", strPath.c_str());
			return;
		}
		if (!strFilter.empty())
		{
			std::printf("計測: %s\n", strPath.c_str());
			BenchLib(data, strFilter);
			return;
		}
		std::printf("計測: %s  %d ch, %lld steps\n", strPath.c_str(), data.GetChannels(), static_cast<long long>(data.GetSteps()));
		const int64_t				nChannels	= data.GetChannels();
		std::vector<HsPlotColumn>	aOut(static_cast<size_t>(COLUMNS * nChannels));
		for (int nThreads : { 1, HsGetThreadCount() })
		{
			// 画面と同じく、チャンネルごとに分けて並列にする
			MeasurePair(nThreads == 1 ? "間引き" : "間引き 並列", REPEAT, [&](bool bRust)
			{
				const auto	pFunc	= bRust ? &HsDecimate : &HsDecimateCpp;
				const auto	start	= std::chrono::steady_clock::now();
				const bool	bOk		= HsParallelInvoke(nChannels, nThreads, [&](int64_t i, int)
				{
					return pFunc(data, static_cast<int>(i), 0, data.GetSteps(), COLUMNS, aOut.data() + i * COLUMNS, nullptr, true, true);
				});
				return bOk ? std::chrono::duration<double>(std::chrono::steady_clock::now() - start).count() : -1.0;
			});
		}
		// 統計-------------------------------------------------------------------------------------
		for (int nThreads : { 1, 0 })
		{
			MeasurePair(nThreads == 1 ? "統計" : "統計 並列", 5, [&](bool bRust)
			{
				return (bRust ? &TimeStatCase : &TimeStatCaseCpp)(data, nThreads, data.GetSteps());
			});
			// 短い区間がたくさんある場合
			MeasurePair(nThreads == 1 ? "統計 24点ごと" : "統計 24点ごと 並列", 5, [&](bool bRust)
			{
				return (bRust ? &TimeStatCase : &TimeStatCaseCpp)(data, nThreads, 24);
			});
		}

		// 積算の足し込み。5回の中央値。全チャンネルを、上下限を付けて4つの区分に分ける。
		// 長さ 0 は積算では全体、統計では0点なので、統計の時間は入らない---------------------------
		IntegCase	c;
		c.anPos.push_back(0);
		c.idc.m_rngInfo.m_daRange[0]	= 0.0;
		for (int nCh = 0; nCh < data.GetChannels(); ++nCh)
		{
			CHsIntegralData	item;
			item.m_strTag			= data.GetChannel(nCh).GetTagName();
			item.m_bUseLowLimit		= true;
			item.m_bUseHighLimit	= true;
			item.m_fLowLimit		= -1000.0f;
			item.m_fHighLimit		= 1000.0f;
			c.idc.Add(item);
		}
		c.idc.m_straStep.Add("総計");
		for (int n = 0; n < 4; ++n)
		{
			c.idc.m_straStep.Add("区分");
			c.idc.m_naPos.Add(data.GetSteps() * n / 4);
			c.idc.m_daPos.Add(static_cast<double>(data.GetSteps() * n / 4));
			c.idc.m_naType.Add(n);
		}
		MeasurePair("積算", 5, [&](bool bRust) { return (bRust ? &TimeIntegCase : &TimeIntegCaseCpp)(data, c); });
		// 1/4 の長さの積算。同時に取る統計を並列にする
		c.idc.m_rngInfo.m_daRange[0]	= static_cast<double>(data.GetSteps() / 4);
		c.nThreads						= 0;
		MeasurePair("積算と統計 並列", 5, [&](bool bRust) { return (bRust ? &TimeIntegCase : &TimeIntegCaseCpp)(data, c); });
		BenchLib(data, strFilter);
	}
}

//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
// [関数]	main
// [機能]	照合する。引数が bench なら計測(番号の代わりにファイル名も使える)、「組の番号 組の数」なら乱数のデータの一部、「file 番号」なら実ファイルの一部だけを行う
// [引数]	argc	: 引数の数
//			argv	: 引数
// [戻値]	0:成功、1:違いか失敗があった
// [備考]	なし
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
int main(int argc, char* argv[])
{
	const std::string	strDir	= HS_SAMPLE_DIR;
	const std::string	aPath[]	= { strDir + "/DATA/4WD_NC.tmd", strDir + "/DATA/4WD.tmd", strDir + "/bin/H22SNS11_20100830-0930.tmd" };
	const bool			bBench	= argc > 1 && std::strcmp(argv[1], "bench") == 0;
	const bool			bFile	= argc > 2 && std::strcmp(argv[1], "file") == 0;
	const int			nParts	= bFile ? 4 : argc > 2 ? std::max(std::atoi(argv[2]), 1) : 1;
	const int			nPart	= argc > 2 ? std::atoi(argv[bFile ? 2 : 1]) : 0;
	if (!bBench && (nPart < 0 || nPart >= nParts))
	{
		std::printf("usage: hs_rust_compare [bench [number, path or sample [item]] | part parts | file 0-3 [path]]\n");
		return 1;
	}
	if (!bBench && !bFile)
	{
		CompareRandom(nPart, nParts);
		CompareGroups(nPart, nParts);
		// 圧縮と FFT はデータによらない。FFT は最初の組だけで比べる
		std::mt19937	rand(20261228u + static_cast<uint32_t>(nPart));
		CompareCodec(120 / nParts, std::string(HS_WORK_DIR) + "/compare_" + std::to_string(nPart), rand);
		if (nPart == 0)
		{
			CompareFft(rand);
		}
	}
	// 引数の文字コードは、Windows では Shift_JIS、Linux では UTF-8
	const auto	Argument	= [&](int i) -> std::string
	{
#ifdef _WIN32
		return i < argc ? CHsConv::SjisToUtf8(argv[i]).GetData() : "";
#else
		return i < argc ? argv[i] : "";
#endif
	};
	if (bBench)
	{
		// 番号がなければ全部のファイル、1桁の番号ならその組、ほかはファイル名
		const std::string	strFile	= Argument(2);
		const bool			bNumber	= strFile.size() == 1 && strFile[0] >= '0' && strFile[0] <= '2';
		for (const std::string& strPath : aPath)
		{
			if (strFile.empty() || (bNumber && strFile[0] - '0' == &strPath - aPath))
			{
				Bench(strPath, Argument(3));
			}
		}
		if (!strFile.empty() && !bNumber)
		{
			Bench(strFile, Argument(3));
		}
		return g_nFail == 0 ? 0 : 1;
	}
	// 実ファイル。引数がなければ、すべての内容を比べる。「file 番号 ファイル名」なら、そのファイルだけ
	const std::string	strOnly	= bFile ? Argument(3) : "";
	for (const std::string& strPath : aPath)
	{
		if (!strOnly.empty())
		{
			CompareFile(strOnly, nPart);
			break;
		}
		for (int i = 0; i < 4; ++i)
		{
			if (bFile ? i == nPart : argc <= 1)
			{
				CompareFile(strPath, i);
			}
		}
	}
	std::printf("間引き %lld 列, 統計 %lld ケース, 積算 %lld ケース(成功 %lld)を照合, 失敗 %d\n", static_cast<long long>(g_nCompared),
		static_cast<long long>(g_nStatCases), static_cast<long long>(g_nIntegCases), static_cast<long long>(g_nIntegOk), g_nFail);
	for (int i = 0; i < static_cast<int>(ELibCase::Count); ++i)
	{
		std::printf("%s %lld ケース%s", LIB_NAMES[i], static_cast<long long>(g_anLibCases[i]), i + 1 < static_cast<int>(ELibCase::Count) ? ", " : "\n");
	}
	return g_nFail == 0 ? 0 : 1;
}
