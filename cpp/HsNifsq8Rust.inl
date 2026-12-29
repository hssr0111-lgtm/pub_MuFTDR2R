//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
//	装置		:	MuFTDR2R 時系列データ表示・解析（C++との境界）
//	ファイル名	:	HsNifsq8Rust.inl
//	目的		:	NIFSQ8 の1ステップの復号と圧縮を Rust で実行する。lib/HsMeas/HsNifsq8.cpp の計算の関数の代わりに入れる
//	作成		:	2026/12/27	渡辺　裕朗
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
// [関数]	CHsNifsq8Decoder::DecodeStep
// [機能]	1ステップを復号する
// [引数]	pWords	: 出力先。GetWordCount() 語の領域が必要
// [戻値]	Step:復号した、End:終端符号、Exhausted:データ不足、FormatError:形式が正しくない
// [備考]	読込バッファーの残りが少ないときは、読み足してから続きを復号する
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
EHsDecodeResult CHsNifsq8Decoder::DecodeStep(uint16_t* pWords)
{
	static_assert(sizeof(CHANNEL) == 116, "Rust の State と同じ並びであること");
	if (m_nWords <= 0 || !pWords)
	{
		return EHsDecodeResult::FormatError;
	}
	if (m_bEnd)
	{
		return EHsDecodeResult::End;
	}
	HsrBitReader	reader	= { m_abIo.GetData(), m_nIoSize, m_nIoPos, m_dwBitBuf, m_nBitCnt, m_bSwap, 0 };
	int64_t			nFirst	= 0;
	int32_t			nResult	= 0;
	while ((nResult = hsr_nifsq8_decode(&reader, m_aChannel.GetData(), m_nWords, m_nStep, &nFirst, pWords)) == 4)
	{
		// 残りを先頭へ移して読み足す---------------------------------------------------------------
		uint8_t*		pBuf	= m_abIo.GetData();
		const int64_t	nRest	= m_nIoSize - reader.nIoPos;
		std::copy(pBuf + reader.nIoPos, pBuf + m_nIoSize, pBuf);
		const int64_t	nRead	= m_pFile->Read(pBuf + nRest, IO_SIZE - nRest);
		m_nIoSize		= nRest + nRead;
		reader.nIoSize	= m_nIoSize;
		reader.nIoPos	= 0;
		reader.nEof		= nRead <= 0;
	}
	m_nIoPos	= reader.nIoPos;
	m_dwBitBuf	= reader.dwBitBuf;
	m_nBitCnt	= reader.nBitCnt;
	switch (nResult)
	{
	case 0:
		++m_nStep;
		return EHsDecodeResult::Step;
	case 1:
		m_bEnd = true;
		return EHsDecodeResult::End;
	case 2:		return EHsDecodeResult::Exhausted;
	default:	return EHsDecodeResult::FormatError;
	}
}

//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
// [関数]	CHsNifsq8Encoder::EncodeStep
// [機能]	1ステップを圧縮して出力する
// [引数]	pWords	: 入力の語。m_nWords 語
// [戻値]	true:成功、false:未準備、または書込み失敗
// [備考]	書込バッファーの空きが少ないときは、書き出してから続きを圧縮する
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
bool CHsNifsq8Encoder::EncodeStep(const uint16_t* pWords)
{
	static_assert(sizeof(CHANNEL) == 116, "Rust の State と同じ並びであること");
	if (m_nWords <= 0 || !pWords)
	{
		return false;
	}
	int64_t	nFirst	= 0;
	int32_t	nResult	= 0;
	while ((nResult = hsr_nifsq8_encode(m_awIo.GetData(), ENCODE_IO_WORDS, &m_nIoPos, &m_nBitCnt, m_aChannel.GetData(),
		pWords, m_nWords, m_nStep, &nFirst)) == 2)
	{
		// 書きかけの語は、書き出した後の先頭に移す-------------------------------------------------
		const uint16_t	wLast	= m_awIo[m_nIoPos];
		Flush();
		m_awIo[0] = wLast;
	}
	if (nResult != 1)
	{
		return false;
	}
	++m_nStep;
	return !m_bError;
}
