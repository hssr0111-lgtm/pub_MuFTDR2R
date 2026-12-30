//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
//	装置		:	MuFTDR2R 時系列データ表示・解析（C++との境界）
//	ファイル名	:	lib.rs
//	目的		:	hs_core を C++ から呼ぶための C ABI。宣言は include/HsRust.h と合わせる
//	作成		:	2026/12/26	渡辺　裕朗
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
use std::mem::{offset_of, size_of};
use std::panic::{AssertUnwindSafe, catch_unwind};

mod analysis;
mod codec;
mod decimate;
mod integ;
mod stat;

use hs_core::axis::TimeAxis;
use hs_core::data::{Channel, DataType, DataView, Sparse};

//---------------------------------------------------------------------------------------------------------------------
//	目的:	周波数の違うグループの行の時間軸
//---------------------------------------------------------------------------------------------------------------------
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct HsrTimeAxis {
	pub num: f64,    // 共通の時間軸の周波数
	pub den: f64,    // グループの周波数(num と同じ単位)
	pub offset: f64, // ずれ [共通の時間軸のステップ]
	pub rows: i64,   // 行の数。0 なら時間軸がない
}

//---------------------------------------------------------------------------------------------------------------------
//	目的:	計測データの参照
//---------------------------------------------------------------------------------------------------------------------
#[repr(C)]
#[derive(Clone, Copy)]
pub struct HsrData {
	pub raw: *const u8,    // 記録値
	pub raw_size: i64,     // 記録値の大きさ [byte]
	pub step_size: i64,    // 1ステップの大きさ [byte]
	pub abs_steps: i64,    // 全ステップ数
	pub steps: i64,        // 遅れの補正で使えるステップ数。遅れの幅がデータより長いと負
	pub axis: HsrTimeAxis, // 記録値がグループの表のとき、その行の時間軸
	pub chunk: *const i64, // 欠測の塊を省いた表の、塊ごとの最初の行。密なら null
	pub chunks: i64,       // 塊の数。0 なら密
	pub stored: i64,       // 持っている行の数
}

//---------------------------------------------------------------------------------------------------------------------
//	目的:	1チャンネルの位置と換算
//---------------------------------------------------------------------------------------------------------------------
#[repr(C)]
#[derive(Clone, Copy)]
pub struct HsrChannel {
	pub data_type: i32,      // HS_TMD_TYPE_xxx
	pub bit_index: i32,      // 接点の、語を共有するチャンネルの中の順番
	pub offset_in_step: u32, // 1ステップ内の位置 [byte]
	pub delay_steps: i32,    // 遅れのステップ数
	pub min_limit: f32,      // 有効範囲の下限(この値は含まない)
	pub max_limit: f32,      // 有効範囲の上限(この値は含まない)
	pub scale_a: f64,        // 換算の傾き
	pub scale_b: f64,        // 換算の切片
}

// 並びが HsRust.h と同じであることを、コンパイル時に確かめる
const _: () = {
	assert!(size_of::<HsrTimeAxis>() == 32 && offset_of!(HsrTimeAxis, rows) == 24);
	assert!(size_of::<HsrData>() == 96 && offset_of!(HsrData, axis) == 40);
	assert!(offset_of!(HsrData, chunk) == 72 && offset_of!(HsrData, stored) == 88);
	assert!(size_of::<HsrChannel>() == 40 && offset_of!(HsrChannel, scale_a) == 24);
};

// hs_core の時間軸にする。行の数が 0 なら Some(None)、扱えない値なら None
fn to_time_axis(src: &HsrTimeAxis) -> Option<Option<TimeAxis>> {
	if src.rows == 0 {
		return Some(None);
	}
	TimeAxis::new(src.num, src.den, src.offset, src.rows).ok().map(Some)
}

// hs_core のチャンネルにする。知らない型や負のビット番号は None
fn to_channel(src: &HsrChannel) -> Option<Channel> {
	Some(Channel {
		data_type: DataType::from_code(src.data_type)?,
		offset: src.offset_in_step as usize,
		bit: u32::try_from(src.bit_index).ok()?,
		scale_a: src.scale_a,
		scale_b: src.scale_b,
		min_limit: src.min_limit.into(),
		max_limit: src.max_limit.into(),
		delay: src.delay_steps.into(),
	})
}

//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
// [関数]	to_view
// [機能]	計測データの参照を作る
// [引数]	src	: C++ から渡された参照
// [戻値]	参照。大きさや塊の表が合わなければ None
// [備考]	塊の番号と範囲は、ここで1回だけ調べる
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
/// # Safety
/// src.raw は null か、raw_size byte 読めること。src.chunk は null か、chunks 個読めること。戻値を使う間、内容が変わらないこと
unsafe fn to_view<'a>(src: &HsrData) -> Option<DataView<'a>> {
	// SAFETY: 呼ぶ側の条件と同じ
	let raw = unsafe { to_slice(src.raw, src.raw_size) }?;
	let step_size = usize::try_from(src.step_size).ok()?;
	// SAFETY: 呼ぶ側の条件と同じ
	let chunks = unsafe { to_slice(src.chunk, src.chunks) }?;
	let sparse = (!chunks.is_empty()).then_some(Sparse {
		chunks,
		stored: src.stored,
	});
	DataView::with_sparse(
		raw,
		step_size,
		src.abs_steps,
		src.steps,
		to_time_axis(&src.axis)?,
		sparse,
	)
	.ok()
}

// 配列の大きさとして使えれば、要素の数を返す
fn to_len<T>(len: i64) -> Option<usize> {
	let len = usize::try_from(len).ok()?;
	(len.checked_mul(size_of::<T>())? <= isize::MAX as usize).then_some(len)
}

/// 読み取り用の配列にする。長さが 0 なら p は null でもよい
/// # Safety
/// p は null か、len 個の初期化済みの要素を読めること。戻値を使う間、内容が変わらないこと
unsafe fn to_slice<'a, T>(p: *const T, len: i64) -> Option<&'a [T]> {
	match to_len::<T>(len)? {
		0 => Some(&[]),
		_ if p.is_null() => None,
		// SAFETY: null ではなく、呼ぶ側が len 個読めることを保証する
		n => Some(unsafe { std::slice::from_raw_parts(p, n) }),
	}
}

/// 書き込み用の配列にする。長さが 0 なら p は null でもよい
/// # Safety
/// p は null か、len 個の初期化済みの要素を読み書きできて、ほかから参照されていないこと
unsafe fn to_slice_mut<'a, T>(p: *mut T, len: i64) -> Option<&'a mut [T]> {
	match to_len::<T>(len)? {
		0 => Some(&mut []),
		_ if p.is_null() => None,
		// SAFETY: null ではなく、呼ぶ側が len 個を読み書きできて、ほかから参照されていないことを保証する
		n => Some(unsafe { std::slice::from_raw_parts_mut(p, n) }),
	}
}

// 処理を実行する。Rust の panic は C++ に伝えられないので、ここで止めて None にする
fn guard<T>(run: impl FnOnce() -> Option<T>) -> Option<T> {
	catch_unwind(AssertUnwindSafe(run)).ok().flatten()
}
