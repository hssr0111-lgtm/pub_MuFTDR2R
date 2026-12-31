//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
//	装置		:	MuFTDR2R 時系列データ表示・解析（C++との境界）
//	ファイル名	:	integ.rs
//	目的		:	積算の C ABI。引数の説明は include/HsRust.h
//	作成		:	2026/12/27	渡辺　裕朗
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
use std::mem::{offset_of, size_of};

use hs_core::integ::{self, Item, Source, Steps};

use crate::{HsrChannel, HsrData, HsrTimeAxis, guard, to_channel, to_slice, to_slice_mut, to_time_axis, to_view};

//---------------------------------------------------------------------------------------------------------------------
//	目的:	積算の1項目
//---------------------------------------------------------------------------------------------------------------------
#[repr(C)]
#[derive(Clone, Copy)]
pub struct HsrIntegItem {
	pub data: HsrData,       // チャンネルの表。rows があれば、行を1ステップとみなした表
	pub rows: HsrTimeAxis,   // 行の時間軸
	pub channel: HsrChannel, // 積算するチャンネル
	pub low_limit: f32,      // 下限
	pub high_limit: f32,     // 上限
	pub use_channel: i32,    // 0:チャンネルがない
	pub use_low_limit: i32,  // 0:下限を使わない
	pub use_high_limit: i32, // 0:上限を使わない
	pub reserved: i32,       // 0
}

// 並びが HsRust.h と同じであることを、コンパイル時に確かめる
const _: () = assert!(size_of::<HsrIntegItem>() == 192 && offset_of!(HsrIntegItem, use_channel) == 176);

/// hs_core の項目にする。使うチャンネルが正しくなければ None
/// # Safety
/// チャンネルを使うなら、src.data.raw は raw_size byte 読めること。戻値を使う間、内容が変わらないこと
unsafe fn to_item<'a>(src: &HsrIntegItem) -> Option<Item<'a>> {
	Some(Item {
		source: if src.use_channel != 0 {
			Some(Source {
				// SAFETY: 呼ぶ側の条件と同じ
				data: unsafe { to_view(&src.data) }?,
				channel: to_channel(&src.channel)?,
				rows: to_time_axis(&src.rows)?,
			})
		} else {
			None
		},
		low: (src.use_low_limit != 0).then_some(src.low_limit.into()),
		high: (src.use_high_limit != 0).then_some(src.high_limit.into()),
	})
}

//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
// [関数]	hsr_integ_add
// [機能]	続いたステップの値を積算値に加える
// [引数]	HsRust.h を参照
// [戻値]	1:成功、0:引数が不正(値は変えない)
// [備考]	なし
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
/// # Safety
/// item は items 個、チャンネルを使う項目の data.raw は raw_size byte、step_pos と step_type は step_count 個読めること。
/// switched は null か1個、sum は rows×items 個の初期化済みの領域で、ほかと重ならないこと
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hsr_integ_add(
	item: *const HsrIntegItem,
	items: i64,
	start: i64,
	top: i64,
	steps: i64,
	correct: i32,
	step_pos: *const i64,
	step_type: *const i32,
	step_count: i64,
	switched: *mut i64,
	sum: *mut f64,
	rows: i64,
) -> i32 {
	guard(|| {
		// SAFETY: 呼ぶ側の条件と同じ
		let item = unsafe { to_slice(item, items)? };
		// SAFETY: 呼ぶ側の条件と同じ
		let (pos, types) = unsafe { (to_slice(step_pos, step_count)?, to_slice(step_type, step_count)?) };
		// SAFETY: 呼ぶ側の条件と同じ
		let (switched, sum) = unsafe { (switched.as_mut()?, to_slice_mut(sum, rows.checked_mul(items)?)?) };
		// SAFETY: 呼ぶ側の条件と同じ
		let item = item.iter().map(|i| unsafe { to_item(i) });
		let item = item.collect::<Option<Vec<_>>>()?;
		let change = Steps::new(pos, types, usize::try_from(rows).ok()?).ok()?;
		let mut count = usize::try_from(*switched).ok()?;
		integ::add(&item, start, top, steps, correct != 0, &change, &mut count, sum).ok()?;
		*switched = i64::try_from(count).ok()?;
		Some(())
	})
	.is_some()
	.into()
}

//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
// [関数]	hsr_integ_end
// [機能]	行の時間軸のある項目の積算値に、時間の比を掛ける
// [引数]	HsRust.h を参照
// [戻値]	1:成功、0:引数が不正(値は変えない)
// [備考]	なし
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
/// # Safety
/// item は hsr_integ_add と同じ。sum は rows×items 個の初期化済みの領域で、ほかと重ならないこと
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hsr_integ_end(item: *const HsrIntegItem, items: i64, sum: *mut f64, rows: i64) -> i32 {
	guard(|| {
		// SAFETY: 呼ぶ側の条件と同じ
		let (item, sum) = unsafe { (to_slice(item, items)?, to_slice_mut(sum, rows.checked_mul(items)?)?) };
		// SAFETY: 呼ぶ側の条件と同じ
		let item = item.iter().map(|i| unsafe { to_item(i) });
		integ::scale_rows(&item.collect::<Option<Vec<_>>>()?, sum);
		Some(())
	})
	.is_some()
	.into()
}

#[cfg(test)]
mod tests {
	use super::*;
	use std::ptr::{null, null_mut};

	// null、数の不一致、知らない型の扱い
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
		let mut item = HsrIntegItem {
			data,
			rows: HsrTimeAxis::default(),
			channel: HsrChannel {
				data_type: 4,
				bit_index: 0,
				offset_in_step: 0,
				delay_steps: 0,
				min_limit: f32::MIN,
				max_limit: f32::MAX,
				scale_a: 1.0,
				scale_b: 0.0,
			},
			low_limit: 2.0,
			high_limit: 3.0,
			use_channel: 1,
			use_low_limit: 1,
			use_high_limit: 1,
			reserved: 0,
		};
		let (pos, types) = ([0i64, 2], [1i32, 0]);
		let (mut switched, mut sum) = (0i64, [0f64; 3]);
		// SAFETY: null か、この試験の中の有効な領域だけを、正しい長さで渡す
		unsafe {
			let (p, t) = (pos.as_ptr(), types.as_ptr());
			let (w, s) = (&raw mut switched, sum.as_mut_ptr());
			assert_eq!(hsr_integ_add(&item, 1, 0, 0, 4, 1, p, t, 2, w, s, 3), 1);
			assert_eq!((*w, *s, *s.add(1), *s.add(2)), (2, 10.0, 6.0, 4.0));
			// 不正な引数では、値も切り替えた回数も変わらない
			assert_eq!(hsr_integ_add(null(), 1, 0, 0, 4, 1, p, t, 2, w, s, 3), 0);
			assert_eq!(hsr_integ_add(&item, 1, 0, 0, 4, 1, null(), t, 2, w, s, 3), 0);
			assert_eq!(hsr_integ_add(&item, 1, 0, 0, 4, 1, p, t, 2, null_mut(), s, 3), 0);
			assert_eq!(hsr_integ_add(&item, 1, 0, 0, 4, 1, p, t, 2, w, null_mut(), 3), 0);
			assert_eq!(hsr_integ_add(&item, 1, 0, 0, 4, 1, p, t, 2, w, s, 2), 0);
			assert_eq!(hsr_integ_add(&item, 1, 0, 0, 4, 1, p, t, 2, w, s, i64::MAX), 0);
			item.channel.data_type = 99;
			assert_eq!(hsr_integ_add(&item, 1, 0, 0, 4, 1, p, t, 2, w, s, 3), 0);
			// チャンネルがなければ、その内容は見ない
			item.use_channel = 0;
			assert_eq!(hsr_integ_add(&item, 1, 0, 0, 4, 1, null(), null(), 0, w, s, 3), 0);
			*w = 0;
			assert_eq!(hsr_integ_add(&item, 1, 0, 0, 4, 1, null(), null(), 0, w, s, 3), 1);
			assert_eq!((*w, *s, *s.add(1), *s.add(2)), (0, 10.0, 6.0, 4.0));
			assert_eq!(hsr_integ_end(null(), 1, s, 3), 0);
			assert_eq!(hsr_integ_end(&item, 1, s, 3), 1);
			assert_eq!(*s, 10.0);
		}
	}
}
