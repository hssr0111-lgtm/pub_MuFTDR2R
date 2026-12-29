#pragma once
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
//	装置		:	MuFTDR2R 時系列データ表示・解析（C++との境界）
//	ファイル名	:	HsRust.h
//	目的		:	Rust の関数の宣言。crates/hs_ffi/src/lib.rs と合わせる
//	作成		:	2026/12/26	渡辺　裕朗
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
#include <cstddef>
#include <cstdint>

struct HsPlotColumn;		// core/HsDecimate.h
struct HsStatSegment;		// core/HsStatAnal.h

//---------------------------------------------------------------------------------------------------------------------
//	目的:	周波数の違うグループの行の時間軸。対応は CHsDataGroup と同じ
//---------------------------------------------------------------------------------------------------------------------
struct HsrTimeAxis
{
	double			dNum;			// 共通の時間軸の周波数
	double			dDen;			// グループの周波数(dNum と同じ単位)
	double			dOffset;		// ずれ [共通の時間軸のステップ]
	int64_t			nRows;			// 行の数。0 なら時間軸がない
};

//---------------------------------------------------------------------------------------------------------------------
//	目的:	計測データの参照。普通の表、グループの表(axis があり、位置で読む)、
//			グループの行を1ステップとみなした表(axis がなく、全ステップ数が行の数)の3通りがある
//---------------------------------------------------------------------------------------------------------------------
struct HsrData
{
	const uint8_t*	pRaw;			// 記録値
	int64_t			nRawSize;		// 記録値の大きさ [byte]
	int64_t			nStepSize;		// 1ステップの大きさ [byte]
	int64_t			nAbsSteps;		// 全ステップ数
	int64_t			nSteps;			// 遅れの補正で使えるステップ数。遅れの幅がデータより長いと負
	HsrTimeAxis		axis;			// 記録値がグループの表のとき、その行の時間軸
};

//---------------------------------------------------------------------------------------------------------------------
//	目的:	1チャンネルの位置と換算
//---------------------------------------------------------------------------------------------------------------------
struct HsrChannel
{
	int32_t			nDataType;		// HS_TMD_TYPE_xxx
	int32_t			nBitIndex;		// 接点の、語を共有するチャンネルの中の順番
	uint32_t		dwOffsetInStep;	// 1ステップ内の位置 [byte]
	int32_t			nDelaySteps;	// 遅れのステップ数
	float			fMinLimit;		// 有効範囲の下限(この値は含まない)
	float			fMaxLimit;		// 有効範囲の上限(この値は含まない)
	double			dScaleA;		// 換算の傾き
	double			dScaleB;		// 換算の切片
};

//---------------------------------------------------------------------------------------------------------------------
//	目的:	表示制限
//---------------------------------------------------------------------------------------------------------------------
struct HsrLimit
{
	HsrData			data;			// 評価するチャンネルの表
	HsrChannel		channel;		// 評価するチャンネル
	double			dThreshold;		// 閾値
	int32_t			nCond;			// CHsDispLimit::m_nCond
	int32_t			nReserved;		// 0
};

//---------------------------------------------------------------------------------------------------------------------
//	目的:	統計に加える表と範囲
//---------------------------------------------------------------------------------------------------------------------
struct HsrStatPart
{
	HsrData			data;			// 表
	int64_t			nPos;			// 最初の表示位置
	int64_t			nSteps;			// ステップ数
};

//---------------------------------------------------------------------------------------------------------------------
//	目的:	積算の1項目
//---------------------------------------------------------------------------------------------------------------------
struct HsrIntegItem
{
	HsrData			data;			// チャンネルの表。rows があれば、行を1ステップとみなした表
	HsrTimeAxis		rows;			// 行の時間軸。あれば元の点だけを、始まる位置の区分に足す
	HsrChannel		channel;		// 積算するチャンネル
	float			fLowLimit;		// 下限。これより小さい値と非数は、下限値にして足す
	float			fHighLimit;		// 上限。これより大きい値は、上限値にして足す
	int32_t			nUseChannel;	// 0:チャンネルがない。何も足さない
	int32_t			nUseLowLimit;	// 0:下限を使わない
	int32_t			nUseHighLimit;	// 0:上限を使わない
	int32_t			nReserved;		// 0
};

//---------------------------------------------------------------------------------------------------------------------
//	目的:	2次元頻度の1軸
//---------------------------------------------------------------------------------------------------------------------
struct HsrAxis
{
	HsrData			data;			// チャンネルの表
	HsrTimeAxis		rows;			// 数える番号が、ほかの表の行の番号のとき、その表の時間軸。行の始まる位置の値を読む
	HsrChannel		channel;		// 数えるチャンネル
	double			dFrom;			// 範囲の下限
	double			dTo;			// 範囲の上限
	double			dTick;			// 区分の幅
	int32_t			nBins;			// 区分の数
	int32_t			nReserved;		// 0
};

//---------------------------------------------------------------------------------------------------------------------
//	目的:	閾値の検索の途中の状態。続きを調べるときはそのまま渡す
//---------------------------------------------------------------------------------------------------------------------
struct HsrCrossState
{
	int64_t			nPos;			// 線を加える位置の候補。最初は 0
	int64_t			nLast;			// 最後に加えた位置。最初は -1
	uint32_t		dwCount;		// 条件を続けて満たした数。最初は 0
	int32_t			nUp;			// 1:閾値以上を探す、0:閾値以下を探す
	int32_t			nEnable;		// 1:線を加えてよい
	int32_t			nSearch;		// 1:続いた数を数えている。最初は 0
};

//---------------------------------------------------------------------------------------------------------------------
//	目的:	指定値の検索の途中の状態。続きを調べるときはそのまま渡す
//---------------------------------------------------------------------------------------------------------------------
struct HsrBandState
{
	int64_t			nLast;			// 最後に加えた位置。最初は -1
	int64_t			nPrev;			// 直前に調べた位置
	int32_t			nInside;		// 1:範囲の中にいる。最初は 0
	int32_t			nReserved;		// 0
};

//---------------------------------------------------------------------------------------------------------------------
//	目的:	フィルターの結果の書き込み先と、結果の番号
//---------------------------------------------------------------------------------------------------------------------
struct HsrFilterTarget
{
	HsrData			data;			// 書く表。pRaw は使わない
	HsrData			other;			// 元のチャンネルが書く表にないとき、その表。なければ pRaw が nullptr
	HsrChannel		source;			// 元のチャンネル
	HsrChannel		dest;			// 書くチャンネル
	HsrTimeAxis		valueRows;		// 結果が行ごとのとき、その時間軸
	int64_t			nValueFirst;	// 最初の結果の番号
	int64_t			nFirst;			// 渡す記録値の最初のステップ
	int32_t			nSame;			// 1:元のチャンネルに上書きする
	int32_t			nReserved;		// 0
};

//---------------------------------------------------------------------------------------------------------------------
//	目的:	NIFSQ8 の復号の読込バッファーとビットバッファー
//---------------------------------------------------------------------------------------------------------------------
struct HsrBitReader
{
	const uint8_t*	pIo;			// 読込バッファー
	int64_t			nIoSize;		// 読込バッファー内の有効な大きさ [byte]
	int64_t			nIoPos;			// 読込バッファー内の次の位置 [byte]
	uint32_t		dwBitBuf;		// ビットバッファー。上位から詰める。未使用の下位は 0
	int32_t			nBitCnt;		// ビットバッファー内の未使用の bit 数
	int32_t			nSwap;			// 1:語の上下の byte を入れ替える
	int32_t			nEof;			// 1:この後のデータはない
};

// Rust 側と同じ並びであることを確かめる
static_assert(sizeof(HsrTimeAxis) == 32 && offsetof(HsrTimeAxis, nRows) == 24);
static_assert(sizeof(HsrData) == 72 && offsetof(HsrData, axis) == 40);
static_assert(sizeof(HsrChannel) == 40 && offsetof(HsrChannel, dScaleA) == 24);
static_assert(sizeof(HsrLimit) == 128 && offsetof(HsrLimit, nCond) == 120);
static_assert(sizeof(HsrStatPart) == 88 && offsetof(HsrStatPart, nPos) == 72);
static_assert(sizeof(HsrIntegItem) == 168 && offsetof(HsrIntegItem, nUseChannel) == 152);
static_assert(sizeof(HsrAxis) == 176 && offsetof(HsrAxis, nBins) == 168);
static_assert(sizeof(HsrCrossState) == 32 && offsetof(HsrCrossState, dwCount) == 16);
static_assert(sizeof(HsrBandState) == 24 && offsetof(HsrBandState, nInside) == 16);
static_assert(sizeof(HsrFilterTarget) == 280 && offsetof(HsrFilterTarget, nValueFirst) == 256);
static_assert(sizeof(HsrBitReader) == 40 && offsetof(HsrBitReader, nSwap) == 32);

extern "C"
{
	//	どの関数も、書き込む領域が重ならなければ、複数のスレッドから同時に呼んでよい。

	//	間引き。引数の意味は HsDecimate と同じ。pData に時間軸があれば、始まる位置が列に入る行だけを数える。pLimit は nullptr なら制限なし。
	//	戻値は 1:成功、0:引数が不正(pOut は変えない)
	int32_t hsr_decimate(const HsrData* pData, const HsrChannel* pChannel, int64_t nStart, int64_t nEnd, int32_t nColumns,
		HsPlotColumn* pOut, const HsrLimit* pLimit, int32_t nCorrect, int32_t nValidRange);

	//	統計の区間を作る。nLimit は使える点数。出力先は、線の数(hsr_stat_multi は線の数×区分の数)だけ要る。
	//	引数の意味は HsStatFromLines などと同じ。戻値は作った数。引数が不正なら -1
	int64_t hsr_stat_from_lines(int64_t nLimit, const int64_t* pPos, int64_t nPos, int32_t nOffset, int32_t nRange,
		HsStatSegment* pOut);
	int64_t hsr_stat_between_lines(int64_t nLimit, const int64_t* pPos, int64_t nPos, int32_t nAlternate, HsStatSegment* pOut);
	//	pDelay と pRange は区分の数だけの配列。nBase は全体のずれ
	int64_t hsr_stat_multi(int64_t nLimit, const int64_t* pPos, int64_t nPos, int32_t nBase, const int32_t* pDelay,
		const int32_t* pRange, int64_t nParts, HsStatSegment* pOut);
	//	等間隔に区切る開始位置。pOut が nullptr なら数だけを返す。nOut は pOut の要素の数
	int64_t hsr_stat_split(int64_t nDispStart, int64_t nDispEnd, int64_t nRange, int64_t* pOut, int64_t nOut);

	//	1区間の統計。begin、add(何回かに分けてよい)、end の順に呼ぶ。
	//	pValue は EHsStatKind の順の6個×チャンネル数、pCount はチャンネル数、pCond は4個。
	//	pPartNo はチャンネルごとの pPart の番号で、nullptr なら全部 0。チャンネルを分けて、別々に加えてもよい。
	//	戻値は 1:成功、0:引数が不正(値は変えない)
	int32_t hsr_stat_begin(int64_t nStart, int64_t nRange, double dRate, double* pCond, double* pValue, int64_t* pCount,
		int64_t nChannels);
	int32_t hsr_stat_add(const HsrStatPart* pPart, int64_t nParts, const HsrChannel* pChannel, const int32_t* pPartNo,
		int32_t nCorrect, double* pValue, int64_t* pCount, int64_t nChannels);
	int32_t hsr_stat_end(double* pValue, const int64_t* pCount, int64_t nChannels);

	//	積算の足し込み。nStart から数えて nTop 番目から nSteps 点を加える。何回かに分けて、順に呼んでよい。
	//	pStepPos と pStepType は、区分の開始位置(nStart から数える)と番号(0から)。区分ごとの積算をしないなら nStepPos は 0。
	//	pSwitched は切り替えた回数で、最初は 0。次の呼び出しにそのまま渡す。
	//	pSum は区分、項目の順に並ぶ nRows×nItems 個で、区分 0 は総計。戻値は 1:成功、0:引数が不正(値は変えない)
	int32_t hsr_integ_add(const HsrIntegItem* pItem, int64_t nItems, int64_t nStart, int64_t nTop,
		int64_t nSteps, int32_t nCorrect, const int64_t* pStepPos, const int32_t* pStepType, int64_t nStepPos,
		int64_t* pSwitched, double* pSum, int64_t nRows);
	//	全部を加えた後に呼ぶ。rows のある項目の積算値に、1行の長さ(ステップ数)を掛ける
	int32_t hsr_integ_end(const HsrIntegItem* pItem, int64_t nItems, double* pSum, int64_t nRows);

	//	2次元頻度。nPos(rows があれば行の番号)から nSteps 点を数えて、行(Y)ごとに列(X)の順に並ぶ pCount に加える(遅れ補正あり)。
	//	nCount は区分の総数。戻値は 1:成功、0:引数が不正(度数は変えない)
	int32_t hsr_hist2d_add(const HsrAxis* pX, const HsrAxis* pY, int64_t nPos, int64_t nSteps,
		uint32_t* pCount, int64_t nCount);

	//	読み取り線の検索。nTop 以上 nEnd 未満を調べて、加える位置を pOut に入れ、その数を pFound に返す。
	//	nCond は HS_AUTOLINE_xxx、pOld は前からある線(昇順)。戻値は次に調べる位置で、pOut が一杯なら nEnd より手前。
	//	pData に時間軸があれば、行の始まる位置だけを調べる。nTop と戻値は行の番号で、nEnd は位置のまま。
	//	引数が不正なら -1
	int64_t hsr_line_cross(const HsrData* pData, const HsrChannel* pChannel, int64_t nTop, int64_t nEnd, int32_t nCorrect,
		int32_t nCond, double dThreshold, uint32_t nContinue, HsrCrossState* pState, const int64_t* pOld, int64_t nOld,
		int64_t* pOut, int64_t nOut, int64_t* pFound);
	int64_t hsr_line_band(const HsrData* pData, const HsrChannel* pChannel, int64_t nTop, int64_t nEnd, int32_t nCorrect,
		int32_t nCond, double dLow, double dHigh, HsrBandState* pState, const int64_t* pOld, int64_t nOld, int64_t* pOut,
		int64_t nOut, int64_t* pFound);

	//	フィルター。戻値はことわりがなければ 1:成功、0:引数が不正。fMin と fMax はチャンネルの有効範囲。
	//	nPos からの値を float で読む(遅れの補正なし)。nWindow が 0 以外なら、無効な値とデータの外を FLT_MAX にする
	int32_t hsr_filter_read(const HsrData* pData, const HsrChannel* pChannel, int64_t nPos, int32_t nWindow, float* pOut,
		int64_t nLen);
	//	nWindow 点ごとの移動平均か中央値。pSrc は hsr_filter_read(nWindow が 0 以外)で読んだ nLen + nWindow - 1 個。
	//	pLowest は中央値で使う。最初は 0 で、次の呼び出しにそのまま渡す
	int32_t hsr_filter_smooth(const float* pSrc, int64_t nWindow, int32_t nMedian, float* pLowest, float* pOut, int64_t nLen);
	//	中央値を nBlock 点ごとに分けて計算するときの、まとまりごとの pLowest の最初の値。nSrc は pSrc の要素の数
	int32_t hsr_filter_lowest(const float* pSrc, int64_t nSrc, int64_t nWindow, int64_t nBlock, float* pLowest,
		int64_t nBlocks);
	//	無効な区間を補間した FFT 用のデータを、nTop 番目から作る。pSrc は開始位置の1点前からの nLen + 1 個。
	//	戻値は次の点の番号で、4096 の倍数か nLen 以上。引数が不正なら -1
	int64_t hsr_filter_fill_gaps(const float* pSrc, float fMin, float fMax, int64_t nTop, float* pOut, int64_t nLen);
	//	FFT の結果の、通さない周波数を 0 にする。nKind は 0:ローパス、1:ハイパス、2:バンドパス
	int32_t hsr_filter_cut(float* pSpectrum, int64_t nLen, float fRate, int32_t nKind, double dFreq1, double dFreq2);
	//	pSum が nullptr なら微分で、pSrc は nLen + 1 個、dFactor は乗数。そうでなければ積分で、dFactor は除数
	int32_t hsr_filter_calculus(const float* pSrc, float fMin, float fMax, double dFactor, double* pSum, float* pOut,
		int64_t nLen);
	//	データ番号 nFrom 以上 nTo 未満の結果を書く。元の値が有効範囲外の点は、元の値を書く。
	//	pRaw は記録値の pTarget->nFirst 行目からの nRawRows 行。遅れのあるチャンネルがなければ、書く範囲だけでよく、
	//	範囲を分けて同時に呼べる。あれば全部の行が要る。pValue は nValues 個の結果の全体
	int32_t hsr_filter_write(const HsrFilterTarget* pTarget, uint8_t* pRaw, int64_t nRawRows, int64_t nFrom, int64_t nTo,
		const float* pValue, int64_t nValues);

	//	実数FFT。pTable は、回転因子の表と前後処理の表(nLen / 4 個ずつ)を続けたもの
	int32_t hsr_fft_real(float* pData, int64_t nLen, int32_t nInverse, const float* pTable);

	//	周波数の変換。fRatio は 元の周波数 / 変換後の周波数。変換後の nTop 番目から nSteps 点の記録値を pOut に入れる
	int32_t hsr_resample(const HsrData* pData, const HsrChannel* pChannel, int64_t nChannels, float fRatio, int64_t nTop,
		int64_t nSteps, uint8_t* pOut);

	//	NIFSQ8 の1ステップの復号と圧縮。pState は CHANNEL(116byte)の配列、pFirst は始める語の番号で最初は 0。
	//	復号の戻値は 0:1ステップ、1:終端符号、2:データ不足、3:形式の誤り、4:読み足してから続きを呼ぶ、-1:引数が不正
	int32_t hsr_nifsq8_decode(HsrBitReader* pReader, void* pState, int64_t nWords, int64_t nStep, int64_t* pFirst,
		uint16_t* pOut);
	//	圧縮の戻値は 1:終わり、2:pIo を書き出してから続きを呼ぶ、0:引数が不正
	int32_t hsr_nifsq8_encode(uint16_t* pIo, int64_t nIo, int64_t* pIoPos, int32_t* pBitFree, void* pState,
		const uint16_t* pWords, int64_t nWords, int64_t nStep, int64_t* pFirst);
}
