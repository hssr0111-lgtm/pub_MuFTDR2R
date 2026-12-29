#pragma once
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
//	装置		:	MuFTDR2R 時系列データ表示・解析（試験）
//	ファイル名	:	test_case_log.h
//	目的		:	照合する結果と進捗の通知を byte 列にためる
//	作成		:	2026/12/27	渡辺　裕朗
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
#include <cstdint>
#include <vector>

#include "core/HsStatAnal.h"
#include "lib/HsMisc/HsProgress.h"

//---------------------------------------------------------------------------------------------------------------------
//	目的:	結果をためる byte 列。Rust版と元のC++版ではクラスの名前が違うので、結果の型はテンプレートで受ける
//---------------------------------------------------------------------------------------------------------------------
struct CaseLog
{
	std::vector<uint8_t>	aData;	// 結果

	template <class TYPE>
	void Add(const TYPE& value)
	{
		const uint8_t*	p	= reinterpret_cast<const uint8_t*>(&value);
		aData.insert(aData.end(), p, p + sizeof(value));
	}
	// 統計の結果
	template <class RESULT>
	void AddStat(const RESULT& r)
	{
		Add(r.GetSegmentCount());
		Add(r.GetChannelCount());
		Add(r.GetTimeStep());
		for (int64_t i = 0; i < r.GetSegmentCount(); ++i)
		{
			for (int n = 0; n < HS_STAT_CONDS; ++n)
			{
				Add(r.GetCond(i, n));
			}
			for (int n = 0; n < r.GetChannelCount() * HS_STAT_KINDS; ++n)
			{
				Add(r.GetValue(n % HS_STAT_KINDS, i, n / HS_STAT_KINDS));
			}
		}
	}
};

//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
// [機能]	CaseProgressクラスの宣言、通知の内容を記録し、決めた回数で中止する
// [備考]	なし
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
class CaseProgress : public IHsProgress
{
public:
	CaseProgress(CaseLog& log, int nCancel) : m_log(log), m_nLeft(nCancel)	{}
	bool OnProgress(int64_t nDone, int64_t nTotal) override
	{
		m_log.Add(nDone);
		m_log.Add(nTotal);
		return m_nLeft < 0 || m_nLeft-- > 0;
	}
	void OnStage(const HsProgressStage& stage) override
	{
		m_log.Add(stage.nJob);
		m_log.Add(stage.nJobs);
		m_log.Add(stage.nPhase);
		m_log.Add(stage.nDone);
		m_log.Add(stage.nTotal);
	}

private:
	CaseLog&	m_log;		// 記録先
	int			m_nLeft;	// 中止までの回数。負は中止しない
};
