//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
//	装置		:	MuFTDR2R 時系列データ表示・解析（データ・計算）
//	ファイル名	:	autoline.rs
//	目的		:	読み取り線の自動追加の検索。計算は C++版の HsAutoLine の SearchCross、SearchBand と同じ
//	作成		:	2026/12/27	渡辺　裕朗
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
use crate::data::{Channel, DataError, DataView};

// 続けて読むステップの数
const BLOCK: usize = 64;

//---------------------------------------------------------------------------------------------------------------------
//	目的:	線を加える条件。番号は HS_AUTOLINE_xxx。知らない番号は、向きを変えずに両方で加える
//---------------------------------------------------------------------------------------------------------------------
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Condition {
	Cross, // 閾値をまたぐ点 / 前後
	Above, // 閾値を越える点 / 先頭
	Below, // 閾値を下回る点 / 終点
	Other,
}

impl Condition {
	pub fn from_code(code: i32) -> Self {
		match code {
			0 => Self::Cross,
			1 => Self::Above,
			2 => Self::Below,
			_ => Self::Other,
		}
	}
}

//---------------------------------------------------------------------------------------------------------------------
//	目的:	閾値の検索の途中の状態
//---------------------------------------------------------------------------------------------------------------------
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CrossState {
	pub pos: i64,    // 線を加える位置の候補
	pub last: i64,   // 最後に加えた位置。最初は -1
	pub count: u32,  // 条件を続けて満たした数
	pub up: i32,     // 0以外:閾値以上を探す、0:閾値以下を探す
	pub enable: i32, // 0以外:線を加えてよい。加えた後は、閾値の手前に戻るまで 0
	pub search: i32, // 0以外:続いた数を数えている
}

//---------------------------------------------------------------------------------------------------------------------
//	目的:	指定値の検索の途中の状態
//---------------------------------------------------------------------------------------------------------------------
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BandState {
	pub last: i64,     // 最後に加えた位置。最初は -1
	pub prev: i64,     // 直前に調べた位置
	pub inside: i32,   // 0以外:範囲の中にいる
	pub reserved: i32, // 0
}

//---------------------------------------------------------------------------------------------------------------------
//	目的:	加える線の受け取り先
//---------------------------------------------------------------------------------------------------------------------
pub struct Lines<'a> {
	old: &'a [i64],     // 検索の前からある線。昇順
	out: &'a mut [i64], // 加えた線
	len: usize,         // 加えた数
}

impl<'a> Lines<'a> {
	pub fn new(old: &'a [i64], out: &'a mut [i64]) -> Self {
		Self { old, out, len: 0 }
	}
	pub fn len(&self) -> usize {
		self.len
	}
	pub fn is_empty(&self) -> bool {
		self.len == 0
	}
	fn is_full(&self) -> bool {
		self.len >= self.out.len()
	}

	// 線を加える。同じ位置の線があれば加えずに false
	fn add(&mut self, pos: i64, last: &mut i64) -> bool {
		if pos == *last || self.old.binary_search(&pos).is_ok() {
			return false;
		}
		self.out[self.len] = pos;
		self.len += 1;
		*last = pos;
		true
	}
}

//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
// [関数]	scan
// [機能]	1点ごとに f を呼び、受け取り先が一杯になったら止める
// [引数]	data	: 対象のデータ
//			ch		: チャンネル
//			range	: 調べる範囲(最初、最後の次)。最後の次は表示位置。最初は表示位置だが、データに時間軸があれば行の番号
//			correct	: true:遅れの補正をする
//			lines	: 加える線の受け取り先
//			f		: 1点ごとの処理。表示位置と値を受け取る
// [戻値]	次に調べる表示位置か行の番号
// [備考]	時間軸があれば、行の値が始まる位置だけを調べる。保持した同じ点を重ねて数えないため
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
fn scan(
	data: &DataView,
	ch: &Channel,
	range: (i64, i64),
	correct: bool,
	lines: &mut Lines,
	mut f: impl FnMut(i64, f64, &mut Lines),
) -> Result<i64, DataError> {
	let (mut top, end) = range;
	data.check_channel(ch)?;
	let mut values = [0.0; BLOCK];
	if let Some(axis) = data.axis() {
		let delay = if correct { ch.delay } else { 0 };
		if top < 0 {
			return Err(DataError::BadRange);
		}
		let (mut positions, mut rows) = ([0; BLOCK], [0; BLOCK]);
		while !lines.is_full() {
			// 続けて読む行。遅れの補正で丸めた位置だけは、行を求め直す
			let mut count = 0;
			for row in (top..axis.rows()).take(BLOCK) {
				let start = axis.row_start(row);
				let pos = (start - delay).max(0);
				if pos >= end {
					break;
				}
				let step = data.step_index(ch, pos, correct);
				positions[count] = pos;
				rows[count] = if step == start { row } else { axis.row_at(step) } as usize;
				count += 1;
			}
			if count == 0 {
				break;
			}
			data.read_steps(ch, &rows[..count], &mut values[..count]);
			for (&pos, &value) in positions[..count].iter().zip(&values) {
				if lines.is_full() {
					break;
				}
				f(pos, value, lines);
				top += 1;
			}
		}
		return Ok(top);
	}
	if top > end || top < 0 {
		return Err(DataError::BadRange);
	}
	while top < end {
		let n = (end - top).min(BLOCK as i64) as usize;
		data.read(ch, top, correct, &mut values[..n]);
		for &x in &values[..n] {
			if lines.is_full() {
				return Ok(top);
			}
			f(top, x, lines);
			top += 1;
		}
	}
	Ok(end)
}

//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
// [関数]	cross
// [機能]	閾値をまたぐ点を検索する(Alt+A, Alt+M)
// [引数]	data		: 対象のデータ
//			ch			: 条件のチャンネル
//			range		: 調べる範囲。scan を参照
//			correct		: true:遅れの補正をする
//			cond		: 条件
//			threshold	: 閾値
//			keep		: 継続条件
//			state		: 途中の状態。続きを調べるときはそのまま渡す
//			lines		: 加える線の受け取り先
// [戻値]	次に調べる位置か行。受け取り先が一杯なら、範囲の途中で止まる
// [備考]	有効範囲の外の点は飛ばす
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
#[allow(clippy::too_many_arguments)]
pub fn cross(
	data: &DataView,
	ch: &Channel,
	range: (i64, i64),
	correct: bool,
	cond: Condition,
	threshold: f64,
	keep: u32,
	state: &mut CrossState,
	lines: &mut Lines,
) -> Result<i64, DataError> {
	let mut s = *state;
	let (mut up, mut enable, mut search) = (s.up != 0, s.enable != 0, s.search != 0);
	let next = scan(data, ch, range, correct, lines, |i, x, lines| {
		if !ch.is_valid(x) {
			return;
		}
		if if up { x >= threshold } else { x <= threshold } {
			// 閾値の向こう側にある点は、最初の位置を控えて続いた数を数える
			if enable {
				if search {
					s.count = s.count.wrapping_add(1);
				} else {
					s.pos = i;
					s.count = 1;
					search = true;
				}
			}
		} else {
			// 手前側に戻った点があれば、数え直して向きを反転する
			enable = true;
			if search {
				s.pos = i;
				up = !up;
				s.count = 0;
			}
		}
		// 継続条件を満たしたら線を加える
		if s.count >= keep {
			let wanted = if up { Condition::Below } else { Condition::Above };
			if cond != wanted && lines.add(s.pos, &mut s.last) {
				enable = false;
			}
			s.count = 0;
			search = false;
			if cond == Condition::Cross {
				up = !up;
			}
		}
	})?;
	(s.up, s.enable, s.search) = (up.into(), enable.into(), search.into());
	*state = s;
	Ok(next)
}

//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
// [関数]	band
// [機能]	low 以上 high 以下の範囲に入る点と、出る直前の点を検索する(Alt+V)
// [引数]	data	: 対象のデータ
//			ch		: 条件のチャンネル
//			range	: 調べる範囲。scan を参照
//			correct	: true:遅れの補正をする
//			cond	: 条件
//			low		: 範囲の下限
//			high	: 範囲の上限
//			state	: 途中の状態。続きを調べるときはそのまま渡す
//			lines	: 加える線の受け取り先
// [戻値]	次に調べる位置か行。受け取り先が一杯なら、範囲の途中で止まる
// [備考]	有効範囲は調べない
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
#[allow(clippy::too_many_arguments)]
pub fn band(
	data: &DataView,
	ch: &Channel,
	range: (i64, i64),
	correct: bool,
	cond: Condition,
	low: f64,
	high: f64,
	state: &mut BandState,
	lines: &mut Lines,
) -> Result<i64, DataError> {
	let (mut last, mut prev) = (state.last, state.prev);
	let mut inside = state.inside != 0;
	let next = scan(data, ch, range, correct, lines, |i, x, lines| {
		let now = x >= low && x <= high;
		if now != inside {
			inside = now;
			if now && cond != Condition::Below {
				lines.add(i, &mut last);
			} else if !now && cond != Condition::Above {
				lines.add(prev, &mut last);
			}
		}
		prev = i;
	})?;
	*state = BandState {
		last,
		prev,
		inside: inside.into(),
		reserved: 0,
	};
	Ok(next)
}
