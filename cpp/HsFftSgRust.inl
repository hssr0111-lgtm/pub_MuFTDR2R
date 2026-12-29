//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
//	装置		:	MuFTDR2R 時系列データ表示・解析（C++との境界）
//	ファイル名	:	HsFftSgRust.inl
//	目的		:	実数FFTを Rust で実行する。lib/HsMath/HsFftSg.cpp の変換の関数の代わりに入れる。三角関数の表は C++ で作る
//	作成		:	2026/12/27	渡辺　裕朗
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
// Rust側の RECURSIVE_N と同じであること。分け方が違うと、丸めの順序が変わる
static_assert(CDFT_RECURSIVE_N == 512);

#ifndef _WIN32
// Linux の clang では、短い点数は元のC++版のほうが速い(Rust版は 8192点以下で最大 1.2 倍の時間)ので、使い分ける。
// 結果はどちらも同じ
constexpr int	MIN_RUST_POINTS	= 16384;
bool HsRealFFTSmall(float* pData, int nSize, bool bInverse, CHsFftWork& work);
#endif

//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
// [関数]	HsRealFFT
// [機能]	単精度の実数FFTを行う
// [引数]	HsFftSg.h を参照
// [戻値]	true:成功、false:点数が 2 の累乗でないか、確保に失敗
// [備考]	表は x87 の三角関数で作るので、C++ に残す
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
bool HsRealFFT(float* pData, int nSize, bool bInverse, CHsFftWork& work)
{
	// 引数の確認===================================================================================
	if (!pData || nSize < 2 || (nSize & (nSize - 1)) != 0)
	{
		return false;
	}
#ifndef _WIN32
	if (nSize < MIN_RUST_POINTS)
	{
		return HsRealFFTSmall(pData, nSize, bInverse, work);
	}
#endif
	// 点数が変わったら、作業域を作り直す===========================================================
	if (work.m_nSize != nSize)
	{
		// ip の先頭が 0 なら、最初の呼出しで表を作る
		if (!work.m_anIp.SetSize(0) || !work.m_anIp.SetSize(2 + (1 << (static_cast<int>(std::log(nSize / 2 + 0.5) / std::log(2.0)) / 2)) + 2)
			|| !work.m_afWork.SetSize(0) || !work.m_afWork.SetSize(nSize * 5 / 4 + 1))
		{
			work.m_nSize = 0;
			return false;
		}
		work.m_nSize = nSize;
	}
	// 表がなければ作る=============================================================================
	int*		pIp		= work.m_anIp.GetData();
	float*		pTable	= work.m_afWork.GetData();
	const int	nTable	= nSize / 4;
	if (nTable > pIp[0])
	{
		FftMakewt(nTable, pIp, pTable);
	}
	if (nTable > pIp[1])
	{
		FftMakect(nTable, pIp, pTable + nTable);
	}
	// 変換=========================================================================================
	return hsr_fft_real(pData, nSize, bInverse, pTable) != 0;
}
