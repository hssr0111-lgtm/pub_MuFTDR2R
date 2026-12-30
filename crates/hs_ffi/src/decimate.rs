//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
//	装置		:	MuFTDR2R 時系列データ表示・解析（C++との境界）
//	ファイル名	:	decimate.rs
//	目的		:	間引きの C ABI
//	作成		:	2026/12/26	渡辺　裕朗
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
use std::mem::{offset_of, size_of};

use hs_core::decimate::{DecimateOption, Limit, LimitCond, PlotColumn, decimate_with};

use crate::{HsrChannel, HsrData, guard, to_channel, to_view};

//---------------------------------------------------------------------------------------------------------------------
//	目的:	表示制限
//---------------------------------------------------------------------------------------------------------------------
#[repr(C)]
pub struct HsrLimit {
	pub data: HsrData,       // 評価するチャンネルの表
	pub channel: HsrChannel, // 評価するチャンネル
	pub threshold: f64,      // 閾値
	pub cond: i32,           // CHsDispLimit::m_nCond
	pub reserved: i32,       // 0
}

// 並びが HsRust.h と同じであることを、コンパイル時に確かめる
const _: () = {
	assert!(size_of::<HsrLimit>() == 152 && offset_of!(HsrLimit, cond) == 144);
	assert!(size_of::<PlotColumn>() == 32 && offset_of!(PlotColumn, valid) == 24);
};

//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
// [関数]	hsr_decimate
// [機能]	表示位置 [start, end) を columns 列に等分し、列ごとの最小、最大、平均を求める
// [引数]	data		: 対象のデータ
//			channel		: チャンネル
//			start		: 表示範囲の最初の位置
//			end			: 表示範囲の最後の次の位置
//			columns		: 列の数
//			out			: 出力先(columns 個)。初期化していなくてよい
//			limit		: 表示制限。null なら制限なし
//			correct		: 0以外:遅れの補正をする
//			valid_range	: 0以外:有効範囲の外の値を除く(表示制限がないときだけ見る)
// [戻値]	1:成功、0:引数が不正(out は変えない)
// [備考]	なし
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
/// # Safety
/// data、channel、limit は null か有効な構造体、data.raw と limit.data.raw は raw_size byte 読めること。
/// out は null か columns 個書けて、ほかの引数の領域と重ならないこと
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hsr_decimate(
	data: *const HsrData,
	channel: *const HsrChannel,
	start: i64,
	end: i64,
	columns: i32,
	out: *mut PlotColumn,
	limit: *const HsrLimit,
	correct: i32,
	valid_range: i32,
) -> i32 {
	let run = || -> Option<()> {
		// SAFETY: 呼ぶ側が、null か有効なポインターであることを保証する
		let (data, channel, limit) = unsafe { (data.as_ref()?, channel.as_ref()?, limit.as_ref()) };
		if out.is_null() {
			return None;
		}
		// SAFETY: 呼ぶ側が、data.raw を raw_size byte 読めることを保証する
		let view = unsafe { to_view(data) }?;
		let channel = to_channel(channel)?;
		let limit = match limit {
			Some(l) => Some(Limit {
				// SAFETY: 呼ぶ側が、limit.data.raw を raw_size byte 読めることを保証する
				data: unsafe { to_view(&l.data) }?,
				channel: to_channel(&l.channel)?,
				cond: LimitCond::from_code(l.cond),
				threshold: l.threshold,
			}),
			None => None,
		};
		let option = DecimateOption {
			limit: limit.as_ref(),
			correct: correct != 0,
			valid_range: valid_range != 0,
		};
		let mut index = 0;
		decimate_with(&view, &channel, start, end, columns, &option, |column| {
			// SAFETY: sink は columns 回だけ呼ばれ、呼ぶ側が out に columns 個書けることを保証する
			unsafe { out.add(index).write(column) };
			index += 1;
		})
		.ok()
	};
	guard(run).is_some().into()
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::HsrTimeAxis;
	use std::ptr::{null, null_mut};

	// 正しい引数では計算し、null や不正な値では 0 を返して出力を変えない
	#[test]
	fn arguments() {
		let raw = [1u8, 2, 3, 4];
		let data = HsrData {
			raw: raw.as_ptr(),
			raw_size: 4,
			step_size: 1,
			abs_steps: 4,
			steps: 4,
			axis: HsrTimeAxis::default(),
			chunk: null(),
			chunks: 0,
			stored: 0,
		};
		let good = HsrChannel {
			data_type: 4,
			bit_index: 0,
			offset_in_step: 0,
			delay_steps: 0,
			min_limit: f32::MIN,
			max_limit: f32::MAX,
			scale_a: 2.0,
			scale_b: 1.0,
		};
		let limit = HsrLimit {
			data,
			channel: good,
			threshold: 5.0,
			cond: 2,
			reserved: 0,
		};
		let keep = PlotColumn {
			min: 1.0,
			max: 2.0,
			avg: 3.0,
			valid: 4,
		};
		let mut out = [keep; 2];
		let call = |data: *const HsrData, ch: *const HsrChannel, columns, out, limit| {
			// SAFETY: null か、この試験の中の有効な領域だけを渡す
			unsafe { hsr_decimate(data, ch, 0, 4, columns, out, limit, 1, 1) }
		};
		let unknown = HsrChannel { data_type: 9, ..good };
		let negative = HsrChannel { bit_index: -1, ..good };
		let short = HsrData { raw_size: 3, ..data };
		let empty = HsrData { raw: null(), ..data };
		let p = out.as_mut_ptr();
		assert_eq!(call(null(), &good, 2, p, null()), 0);
		assert_eq!(call(&data, null(), 2, p, null()), 0);
		assert_eq!(call(&data, &good, 2, null_mut(), null()), 0);
		assert_eq!(call(&data, &good, 0, p, null()), 0);
		assert_eq!(call(&data, &unknown, 2, p, null()), 0);
		assert_eq!(call(&data, &negative, 2, p, null()), 0);
		assert_eq!(call(&short, &good, 2, p, null()), 0);
		assert_eq!(call(&empty, &good, 2, p, null()), 0);
		assert_eq!(out, [keep; 2]);

		let p = out.as_mut_ptr();
		assert_eq!(call(&data, &good, 2, p, null()), 1);
		assert_eq!(
			out[0],
			PlotColumn {
				min: 3.0,
				max: 5.0,
				avg: 4.0,
				valid: 2
			}
		);
		assert_eq!(
			out[1],
			PlotColumn {
				min: 7.0,
				max: 9.0,
				avg: 8.0,
				valid: 2
			}
		);
		let p = out.as_mut_ptr();
		assert_eq!(call(&data, &good, 2, p, &limit), 1);
		assert_eq!(out[1], PlotColumn::default());

		// 時間軸のある表。行の数が合わないか、扱えない周波数なら失敗
		let axis = HsrTimeAxis {
			num: 2.0,
			den: 1.0,
			offset: 0.0,
			rows: 4,
		};
		let rows = HsrData {
			abs_steps: 8,
			steps: 8,
			axis,
			..data
		};
		let p = out.as_mut_ptr();
		assert_eq!(call(&rows, &good, 2, p, null()), 1);
		assert_eq!((out[0].valid, out[1].valid), (1, 1));
		for axis in [HsrTimeAxis { rows: 5, ..axis }, HsrTimeAxis { den: 3.0, ..axis }] {
			assert_eq!(call(&HsrData { axis, ..rows }, &good, 2, p, null()), 0);
		}

		// 欠測の塊を省いた表。塊の表が合わなければ失敗して、出力を変えない
		let top = [0i64];
		let sparse = HsrData {
			chunk: top.as_ptr(),
			chunks: 1,
			..data
		};
		let p = out.as_mut_ptr();
		assert_eq!(call(&sparse, &good, 2, p, null()), 1);
		assert_eq!((out[0].min, out[1].max), (3.0, 9.0));
		let before = out;
		let bad = [1i64];
		let negative = [-1i64];
		for broken in [
			HsrData {
				chunk: bad.as_ptr(),
				..sparse
			},
			HsrData {
				chunk: negative.as_ptr(),
				..sparse
			},
			HsrData {
				chunk: null(),
				..sparse
			},
			HsrData { chunks: -1, ..sparse },
			HsrData { stored: -1, ..sparse },
			HsrData { stored: 4, ..sparse },
		] {
			let p = out.as_mut_ptr();
			assert_eq!(call(&broken, &good, 2, p, null()), 0);
			assert_eq!(out, before);
		}
	}
}
