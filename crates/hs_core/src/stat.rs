//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
//	装置		:	MuFTDR2R 時系列データ表示・解析（データ・計算）
//	ファイル名	:	stat.rs
//	目的		:	統計演算(平均、最小、最大、標準偏差、合計、二乗和)と、区間の指定。計算は C++版の HsStatAnal と同じ
//	作成		:	2026/12/26	渡辺　裕朗
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
use crate::data::{Channel, DataError, DataView};

// 区切る開始位置の数の上限
const MAX_POSITIONS: i64 = 1_000_000;
// 1チャンネルを続けて読むステップ数の上限と、その間の記録値の大きさ [byte]。キャッシュに載る量にする
const MAX_BLOCK: usize = 512;
const BLOCK_BYTES: usize = 128 * 1024;

//---------------------------------------------------------------------------------------------------------------------
//	目的:	統計をとる1区間。C++版の HsStatSegment と同じ並び
//---------------------------------------------------------------------------------------------------------------------
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Segment {
	pub start: i64, // 区間の開始位置
	pub range: i64, // start から start+range の手前まで
}

//---------------------------------------------------------------------------------------------------------------------
//	目的:	1チャンネルの統計。C++版の EHsStatKind と同じ順番
//---------------------------------------------------------------------------------------------------------------------
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct StatValues {
	pub avg: f64,   // 平均。有効な点がなければ非数
	pub min: f64,   // 最小。有効な点がなければ f64::MAX
	pub max: f64,   // 最大。有効な点がなければ f64::MIN
	pub stdev: f64, // n-1 で割る標準偏差。1点以下は f64::MIN
	pub sum: f64,   // 合計
	pub sum2: f64,  // 二乗和
}

impl StatValues {
	pub const EMPTY: Self = Self {
		avg: 0.0,
		min: f64::MAX,
		max: f64::MIN,
		stdev: 0.0,
		sum: 0.0,
		sum2: 0.0,
	};
}

// 0 <= start <= end <= limit なら区間にする。limit は使える点数
pub fn segment(limit: i64, start: i64, end: i64) -> Option<Segment> {
	(start >= 0 && start <= end && end <= limit).then(|| Segment {
		start,
		range: end - start,
	})
}

// 読み取り線の位置。旧版の32bitの範囲に収める
fn clamp_line(pos: i64) -> i64 {
	pos.clamp(i32::MIN.into(), u32::MAX.into())
}

// 読み取り線の位置 + offset から range 点の区間。範囲外の区間は飛ばす
pub fn from_lines(limit: i64, lines: &[i64], offset: i32, range: i32) -> impl Iterator<Item = Segment> {
	lines.iter().filter_map(move |&pos| {
		let start = clamp_line(pos) + i64::from(offset);
		segment(limit, start, start + i64::from(range))
	})
}

// 読み取り線の間の区間。alternate は 1-2, 3-4, … だけ
pub fn between_lines(limit: i64, lines: &[i64], alternate: bool) -> impl Iterator<Item = Segment> {
	let step = if alternate { 2 } else { 1 };
	lines
		.windows(2)
		.step_by(step)
		.filter_map(move |w| segment(limit, w[0], w[1]))
}

//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
// [関数]	multi
// [機能]	読み取り線ごとに、全区分の区間を作る
// [引数]	limit	: 使える点数
//			lines	: 読み取り線の位置
//			base	: 全体の開始位置のずれ
//			parts	: 区分ごとの (開始位置のずれ, 点数)
// [戻値]	区間の列挙。範囲外の区間は飛ばす
// [備考]	なし
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
pub fn multi<'a>(
	limit: i64,
	lines: &'a [i64],
	base: i32,
	parts: impl Iterator<Item = (i32, i32)> + Clone + 'a,
) -> impl Iterator<Item = Segment> + 'a {
	lines.iter().flat_map(move |&pos| {
		let top = clamp_line(pos) + i64::from(base);
		parts.clone().filter_map(move |(delay, range)| {
			let start = top + i64::from(delay);
			segment(limit, start, start + i64::from(range))
		})
	})
}

//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
// [関数]	split_positions
// [機能]	表示範囲を等間隔に区切る開始位置を作る
// [引数]	start	: 表示範囲の開始位置
//			end		: 表示範囲の終了位置
//			range	: 区切る点数
// [戻値]	開始位置の列挙。指定が正しくないか、多すぎれば None
// [備考]	旧版と同じく、end - range より手前から始まる分だけ
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
pub fn split_positions(start: i64, end: i64, range: i64) -> Option<impl Iterator<Item = i64>> {
	if start < 0 || range < 1 || end < range || (end - range - start) / range > MAX_POSITIONS {
		return None;
	}
	Some((start..end - range).step_by(usize::try_from(range).ok()?))
}

// 条件列(開始位置、点数、開始時刻、長さ)。開始位置は、旧版と同じく符号なし32bitにする
pub fn conditions(start: i64, range: i64, rate: f64) -> [f64; 4] {
	let pos = f64::from(start as u32);
	[pos, range as f64, pos / rate, range as f64 / rate]
}

//---------------------------------------------------------------------------------------------------------------------
//	目的:	集計する表と範囲。周波数の違うグループは、行を1ステップとみなした表を別に渡す
//---------------------------------------------------------------------------------------------------------------------
#[derive(Clone, Copy, Debug)]
pub struct Part<'a> {
	pub data: DataView<'a>, // 表
	pub pos: i64,           // 最初の表示位置。範囲外の扱いは DataView::value と同じ
	pub steps: i64,         // ステップ数
}

//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
// [関数]	add
// [機能]	続いたステップの値を、全チャンネルの最小、最大、合計、二乗和、点数に加える
// [引数]	parts		: 表と範囲
//			channel		: 番号から、表の番号とチャンネルを返す関数。不正なら None。短い範囲で何度も呼ばれるので、
//						  並びを作らずに済む形にする
//			correct		: true:遅れの補正をする
//			values		: チャンネルごとの統計。最初は StatValues::EMPTY
//			counts		: チャンネルごとの有効な点の数。最初は 0
// [戻値]	引数が不正ならエラー(値は変えない)
// [備考]	チャンネルごとに位置の順に足すので、何回に分けて呼んでも結果は1ビットも変わらない
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
pub fn add(
	parts: &[Part],
	channel: impl Fn(usize) -> Option<(usize, Channel)>,
	correct: bool,
	values: &mut [StatValues],
	counts: &mut [i64],
) -> Result<(), DataError> {
	let range_ok = |p: &Part| p.steps >= 0 && p.pos.checked_add(p.steps).is_some();
	if !parts.iter().all(range_ok) || values.len() != counts.len() {
		return Err(DataError::BadRange);
	}
	for i in 0..values.len() {
		let (part, ch) = channel(i).ok_or(DataError::BadChannel)?;
		parts.get(part).ok_or(DataError::BadChannel)?.data.check_channel(&ch)?;
	}

	let steps = parts.iter().map(|p| p.steps).max().unwrap_or(0);
	let step_size = parts.iter().map(|p| p.data.step_size()).max().unwrap_or(1);
	let block = (BLOCK_BYTES / step_size).clamp(16, MAX_BLOCK) as i64;
	// 換算と集計を分けると、換算をまとめて計算できるので速い
	let mut buf = [0.0; MAX_BLOCK];
	let mut top = 0;
	while top < steps {
		for (i, (value, n)) in values.iter_mut().zip(counts.iter_mut()).enumerate() {
			let Some((part, ch)) = channel(i) else { continue };
			let part = &parts[part];
			let count = block.min(part.steps - top);
			if count <= 0 || part.data.abs_steps() == 0 {
				continue;
			}
			// 集計の途中の値はローカル変数に写して、内側のループで更新する
			let (mut v, mut valid) = (*value, *n);
			let mut pos = part.pos + top;
			if part.data.is_sparse() {
				pos = skip_blank(&part.data, &ch, pos, pos + count, correct);
			}
			let buf = &mut buf[..(part.pos + top + count - pos) as usize];
			part.data.read(&ch, pos, correct, buf);
			for &x in buf.iter() {
				if ch.is_valid(x) {
					v.sum += x;
					v.sum2 += x * x;
					v.min = if x < v.min { x } else { v.min };
					v.max = if x > v.max { x } else { v.max };
					valid += 1;
				}
			}
			(*value, *n) = (v, valid);
		}
		top += block;
	}
	Ok(())
}

// [pos, end) の先頭の欠測の塊を、欠測の値が有効範囲の外なら飛ばした位置を返す。
// 密な表の集計に展開されると遅くなるので、分けておく
#[inline(never)]
fn skip_blank(data: &DataView, ch: &Channel, mut pos: i64, end: i64, correct: bool) -> i64 {
	while pos < end {
		let blank = data.blank_run(ch, pos, end - pos, correct);
		if blank == 0 || data.value(ch, pos, correct).is_some() {
			break;
		}
		pos += blank;
	}
	pos
}

// 合計と点数から、平均と標準偏差を求める
pub fn finish(value: &mut StatValues, count: i64) {
	let n = count as f64;
	value.avg = value.sum / n;
	value.stdev = if count > 1 {
		((n * value.sum2 - value.sum * value.sum) / (n * (n - 1.0))).sqrt()
	} else {
		f64::MIN
	};
}
