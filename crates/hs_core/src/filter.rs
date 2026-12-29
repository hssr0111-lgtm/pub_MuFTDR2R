//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
//	装置		:	MuFTDR2R 時系列データ表示・解析（データ・計算）
//	ファイル名	:	filter.rs
//	目的		:	フィルターの計算。計算は C++版の HsFilter と同じで、double で計算してから float に丸める
//	作成		:	2026/12/27	渡辺　裕朗
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
use std::cmp::Ordering;

use crate::axis::TimeAxis;
use crate::data::{Channel, DataError, DataView, ftol, step_index};

// 移動平均で、同時に計算する点の数
const LANES: usize = 8;
// 続けて読むステップの数
const BLOCK: usize = 256;
// 中央値で、並べた値を1つずつずらす長さの上限
const SHORT: usize = 64;
// 移動平均と中央値の作業配列での、無効な値
const INVALID: f32 = f32::MAX;
// SetDataFFT で、C++ に戻って進捗を通知する間隔
const NOTIFY: usize = 4096;

//---------------------------------------------------------------------------------------------------------------------
//	目的:	有効範囲の判定。非数は範囲外
//---------------------------------------------------------------------------------------------------------------------
#[derive(Clone, Copy, Debug)]
pub struct Limit {
	min: f32,   // 有効範囲の下限
	max: f32,   // 有効範囲の上限
	used: bool, // 有効範囲の指定があるか
}

impl Limit {
	// 上下限が両方 0、または下限が上限以上のときは、判定しない
	pub fn new(min: f32, max: f32) -> Self {
		let zero = min == 0.0 && max == 0.0;
		Self {
			min,
			max,
			used: !zero && (min < max || min.is_nan() || max.is_nan()),
		}
	}
	// 範囲外か。上下限の値も範囲外
	#[inline(always)]
	fn is_out(&self, x: f64) -> bool {
		self.used && !self.is_in(x)
	}
	// 指定の有無にかかわらず、値が範囲内か
	#[inline(always)]
	fn is_in(&self, x: f64) -> bool {
		x > self.min.into() && x < self.max.into()
	}
}

// 続いた位置の工学値を、遅れの補正をせずに float で読む。有効範囲は調べない
pub fn read(data: &DataView, ch: &Channel, pos: i64, out: &mut [f32]) -> Result<(), DataError> {
	data.check_channel(ch)?;
	let mut values = [0.0; BLOCK];
	let mut top = pos;
	for part in out.chunks_mut(BLOCK) {
		let values = &mut values[..part.len()];
		data.read(ch, top, false, values);
		for (o, &x) in part.iter_mut().zip(values.iter()) {
			*o = x as f32;
		}
		top += part.len() as i64;
	}
	Ok(())
}

//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
// [関数]	read_window
// [機能]	移動平均と中央値の作業配列を作る。無効な値と、データの外の位置は f32::MAX にする
// [引数]	data	: 対象のデータ
//			ch		: チャンネル
//			pos		: 作業配列の先頭のデータ番号。負でもよい
//			out		: 作業配列
// [戻値]	チャンネルが不正ならエラー
// [備考]	遅れの補正はしない
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
pub fn read_window(data: &DataView, ch: &Channel, pos: i64, out: &mut [f32]) -> Result<(), DataError> {
	data.check_channel(ch)?;
	out.fill(INVALID);
	let len = out.len() as i64;
	let end = pos.checked_add(len).ok_or(DataError::BadRange)?;
	let (from, to) = (pos.max(0), end.min(data.abs_steps()));
	if from >= to {
		return Ok(());
	}
	let mut values = [0.0; BLOCK];
	let mut top = from;
	for part in out[(from - pos) as usize..(to - pos) as usize].chunks_mut(BLOCK) {
		let values = &mut values[..part.len()];
		data.read(ch, top, false, values);
		for (o, &x) in part.iter_mut().zip(values.iter()) {
			*o = if ch.is_valid(x) { x as f32 } else { INVALID };
		}
		top += part.len() as i64;
	}
	Ok(())
}

//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
// [関数]	moving_average
// [機能]	window 点ごとの、有効な値の平均を求める
// [引数]	src		: read_window の配列。out.len() + window - 1 点以上
//			window	: 平均する点数
//			out		: 結果
// [戻値]	点数が合わなければエラー
// [備考]	1点の中で足す順番は C++版と同じ。複数の点を同時に計算する。有効な値がなければ非数
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
pub fn moving_average(src: &[f32], window: usize, out: &mut [f32]) -> Result<(), DataError> {
	check_window(src, window, out)?;
	for (i, part) in out.chunks_mut(LANES).enumerate() {
		let src = &src[i * LANES..][..window + part.len() - 1];
		if part.len() == LANES {
			let (mut total, mut count) = ([0.0f64; LANES], [0.0f64; LANES]);
			for w in src.windows(LANES) {
				for k in 0..LANES {
					// -0.0 は、足しても値が変わらない
					let valid = w[k] != INVALID;
					total[k] += if valid { f64::from(w[k]) } else { -0.0 };
					count[k] += if valid { 1.0 } else { 0.0 };
				}
			}
			for k in 0..LANES {
				part[k] = (total[k] / count[k]) as f32;
			}
		} else {
			for (o, w) in part.iter_mut().zip(src.windows(window)) {
				let (mut total, mut count) = (0.0, 0.0);
				for &x in w.iter().filter(|&&x| x != INVALID) {
					total += f64::from(x);
					count += 1.0;
				}
				*o = (total / count) as f32;
			}
		}
	}
	Ok(())
}

//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
// [関数]	moving_median
// [機能]	window 点ごとの、有効な値の中央値を求める
// [引数]	src		: read_window の配列。out.len() + window - 1 点以上
//			window	: 点数
//			lowest	: 直前の、有効な値があった区間の最小値。最初は 0 で、続きを計算するときはそのまま渡す
//			out		: 結果
// [戻値]	点数が合わなければエラー
// [備考]	並べた値を保ち、1点ずつ出し入れする。有効な値がなければ lowest になる(旧版の作業配列の残り)。
//			同じ大きさの値は、区間の中の順に並べる
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
pub fn moving_median(src: &[f32], window: usize, lowest: &mut f32, out: &mut [f32]) -> Result<(), DataError> {
	check_window(src, window, out)?;
	// 最初の区間。有効な値を、同じ大きさなら元の順に並べる
	let mut sorted: Vec<f32> = src[..window].iter().copied().filter(|&x| x != INVALID).collect();
	sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(Ordering::Equal));
	for (i, o) in out.iter_mut().enumerate() {
		if i > 0 {
			slide(&mut sorted, src[i - 1], src[i + window - 1]);
		}
		if let Some(&first) = sorted.first() {
			*lowest = first;
		}
		*o = sorted.get(sorted.len() / 2).copied().unwrap_or(*lowest);
	}
	Ok(())
}

//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
// [関数]	block_lowest
// [機能]	中央値を block 点ごとに分けて計算するときの、まとまりごとの lowest の初期値を求める
// [引数]	src		: read_window の配列。結果の点数 + window - 1 点以上
//			window	: 点数
//			block	: まとまりの点数
//			out		: まとまりごとの初期値
// [戻値]	点数が合わなければエラー
// [備考]	初期値は、有効な値がある、まとまりより前の最後の区間の最小値。まとまりの最初の区間に有効な値があれば
//			使われないので 0 にする
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
pub fn block_lowest(src: &[f32], window: usize, block: usize, out: &mut [f32]) -> Result<(), DataError> {
	let needed = out
		.len()
		.checked_sub(1)
		.map_or(Some(0), |n| n.checked_mul(block)?.checked_add(window));
	if window == 0 || block == 0 || needed.is_none_or(|n| n > src.len()) {
		return Err(DataError::BadRange);
	}
	let mut last = None; // 見終わった中の、最後の有効な値の番号
	let mut seen = 0; // 見終わった数
	for (j, o) in out.iter_mut().enumerate() {
		let top = j * block;
		if let Some(n) = src[seen..top + window].iter().rposition(|&x| x != INVALID) {
			last = Some(seen + n);
		}
		seen = top + window;
		*o = match last {
			// n より後ろに有効な値はないので、n から始まる区間の有効な値は、これだけになる
			Some(n) if n < top => src[n],
			_ => 0.0,
		};
	}
	Ok(())
}

// 並べた値から old を除いて new を加える。同じ大きさの値の中では、old は先頭にあり、new は末尾に入る
#[inline(always)]
fn slide(sorted: &mut Vec<f32>, old: f32, new: f32) {
	if old == INVALID || new == INVALID || sorted.len() > SHORT {
		if old != INVALID {
			sorted.remove(sorted.partition_point(|&v| v < old));
		}
		if new != INVALID {
			sorted.insert(sorted.partition_point(|&v| v <= new), new);
		}
		return;
	}
	// 短いときは、old の場所から new の場所まで1つずつずらす
	let Some(mut i) = sorted.iter().position(|&v| v >= old) else {
		return;
	};
	while i + 1 < sorted.len() && sorted[i + 1] <= new {
		sorted[i] = sorted[i + 1];
		i += 1;
	}
	while i > 0 && sorted[i - 1] > new {
		sorted[i] = sorted[i - 1];
		i -= 1;
	}
	sorted[i] = new;
}

// 移動平均と中央値の点数を確かめる
fn check_window(src: &[f32], window: usize, out: &[f32]) -> Result<(), DataError> {
	let needed = out.len().checked_add(window);
	if window == 0 || needed.is_none_or(|n| n > src.len() + 1) {
		return Err(DataError::BadRange);
	}
	Ok(())
}

//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
// [関数]	fill_gaps
// [機能]	FFT 用のデータを作る。無効な区間は前後の値で直線補間する
// [引数]	src		: 開始位置の1点前からの値(out.len() + 1 点)
//			limit	: 有効範囲
//			top		: 始める点の番号
//			out		: 作ったデータ。最初は 0
// [戻値]	次の点の番号。NOTIFY の倍数か out.len() 以上で止まる。点数が合わなければエラー
// [備考]	旧版と同じく、無効な区間の直後の1点は 0 のまま
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
pub fn fill_gaps(src: &[f32], limit: &Limit, top: usize, out: &mut [f32]) -> Result<usize, DataError> {
	let steps = out.len();
	if src.len() != steps + 1 {
		return Err(DataError::BadRange);
	}
	let mut i = top;
	while i < steps {
		let value = src[i + 1];
		if !limit.is_out(value.into()) {
			out[i] = value;
			i += 1;
		} else {
			// 無効な区間の終わりを探す。next は直後の値で、終わりがなければ最後の値
			let before = src[i];
			let mut next = before;
			let mut count = 1;
			for &x in &src[i + 2..] {
				next = x;
				if limit.is_in(x.into()) {
					break;
				}
				count += 1;
			}
			let gap = &mut out[i..i + count];
			if limit.is_in(before.into()) {
				let slope = if limit.is_in(next.into()) {
					((f64::from(next) - f64::from(before)) / (count + 1) as f64) as f32
				} else {
					0.0
				};
				for (j, o) in gap.iter_mut().enumerate() {
					*o = (f64::from(before) + f64::from(slope) * j as f64) as f32;
				}
			} else {
				gap.fill(next);
			}
			i += count + 1;
		}
		if i.is_multiple_of(NOTIFY) {
			break;
		}
	}
	Ok(i)
}

//---------------------------------------------------------------------------------------------------------------------
//	目的:	通す周波数
//---------------------------------------------------------------------------------------------------------------------
#[derive(Clone, Copy, Debug)]
pub enum Pass {
	Low(f64),       // 遮断周波数より下 [Hz]
	High(f64),      // 遮断周波数以上 [Hz]
	Band(f64, f64), // 2つの周波数の間 [Hz]。どちらが大きくてもよい
}

//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
// [関数]	cut
// [機能]	実数FFTの結果の、通さない周波数の区画を 0 にする
// [引数]	spectrum	: 実部と虚部の交互。[1] は最高周波数の実部。点数は 2 以上の偶数
//			rate		: サンプリング周波数 [Hz]
//			pass		: 通す周波数
// [戻値]	なし
// [備考]	なし
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
pub fn cut(spectrum: &mut [f32], rate: f32, pass: Pass) {
	let half = spectrum.len() / 2;
	let bins = half + 1;
	let delta = f64::from(rate) / spectrum.len() as f64;
	// 周波数の区画の番号。最高周波数より上は bins。C++版と同じく、非数は bins、負は大きな番号になる
	let index = |freq: f64| {
		let d = freq / delta;
		if d < bins as f64 { ftol(d) as u32 as usize } else { bins }
	};
	let mut zero = |from: usize, to: usize| {
		for i in from..to.min(half) {
			spectrum[2 * i] = 0.0;
			if i != 0 {
				spectrum[2 * i + 1] = 0.0;
			}
		}
		if from <= half && half < to {
			spectrum[1] = 0.0;
		}
	};
	match pass {
		Pass::Low(f) => zero(index(f), bins),
		Pass::High(f) => zero(0, index(f)),
		Pass::Band(a, b) => {
			// C++版の std::min、std::max と同じ選び方
			let (low, high) = if b < a { (b, a) } else { (a, b) };
			zero(0, index(low));
			zero(index(high), bins);
		}
	}
}

//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
// [関数]	differentiate
// [機能]	隣の点との差に factor を掛ける
// [引数]	src		: 値(out.len() + 1 点)
//			limit	: 有効範囲
//			factor	: 乗数
//			out		: 結果。out[i] は src[i + 1] - src[i]
// [戻値]	なし
// [備考]	前後のどちらかが有効範囲外の点は、下限値にする
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
pub fn differentiate(src: &[f32], limit: &Limit, factor: f64, out: &mut [f32]) {
	for (o, w) in out.iter_mut().zip(src.windows(2)) {
		let (a, b) = (f64::from(w[0]), f64::from(w[1]));
		*o = if limit.is_out(a) || limit.is_out(b) {
			limit.min
		} else {
			((b - a) * factor) as f32
		};
	}
}

// 値を divisor で割って足していく。範囲外の値は足さない。sum は前の点までの和
pub fn integrate(src: &[f32], limit: &Limit, divisor: f64, sum: &mut f64, out: &mut [f32]) {
	let mut total = *sum;
	for (o, &x) in out.iter_mut().zip(src) {
		if !limit.is_out(x.into()) {
			total += f64::from(x) / divisor;
		}
		*o = total as f32;
	}
	*sum = total;
}

//---------------------------------------------------------------------------------------------------------------------
//	目的:	結果の書き込み先。記録値は別に渡す
//---------------------------------------------------------------------------------------------------------------------
#[derive(Clone, Copy, Debug)]
pub struct Target<'a> {
	pub step_size: usize,            // 書く表の1ステップの大きさ [byte]
	pub abs_steps: i64,              // 書く表の全ステップ数
	pub steps: i64,                  // 書く表の、遅れの補正で使えるステップ数
	pub first: i64, // 渡す記録値の最初のステップ。遅れのあるチャンネルがなければ、書く範囲だけを渡せる
	pub other: Option<DataView<'a>>, // 元のチャンネルが書く表にないとき、その表
	pub source: Channel, // 元のチャンネル
	pub dest: Channel, // 書くチャンネル
	pub same: bool, // true:元のチャンネルに上書きする
}

//---------------------------------------------------------------------------------------------------------------------
//	目的:	書く結果
//---------------------------------------------------------------------------------------------------------------------
#[derive(Clone, Copy, Debug)]
pub struct Values<'a> {
	pub values: &'a [f32],      // 結果
	pub first: i64,             // 最初の結果の番号
	pub rows: Option<TimeAxis>, // 結果が行ごとのとき、その時間軸。None なら結果の番号はデータ番号
}

impl Values<'_> {
	// データ番号 pos に書く結果。なければ None
	fn get(&self, pos: i64) -> Option<f32> {
		let index = self.rows.map_or(pos, |rows| rows.row_at(pos)) - self.first;
		self.values.get(usize::try_from(index).ok()?).copied()
	}
}

//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
// [関数]	write_back
// [機能]	続いた点の結果を書く。元の値が有効範囲外の点は、元の値を書く
// [引数]	raw		: 記録値。target.first からの行
//			target	: 書き込み先
//			limit	: 書くチャンネルの有効範囲
//			range	: 書くデータ番号の範囲(最初、最後の次)
//			values	: 結果
// [戻値]	引数が不正ならエラー(記録値は変えない)
// [備考]	旧版と同じく、有効範囲外の点だけ遅れ補正をした位置に書く
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
pub fn write_back(
	raw: &mut [u8],
	target: &Target,
	limit: &Limit,
	range: (i64, i64),
	values: &Values,
) -> Result<(), DataError> {
	// 条件チェック=================================================================================
	let Target {
		step_size,
		abs_steps,
		steps,
		first,
		source,
		dest,
		..
	} = *target;
	let (from, to) = range;
	if step_size == 0 || first < 0 || from < first || to < from || to > abs_steps {
		return Err(DataError::BadRange);
	}
	if from == to {
		return Ok(());
	}
	let rows = (raw.len() / step_size) as i64;
	// 遅れがあると範囲の外の行にも書くので、全部の行が要る
	let delayed = steps != abs_steps;
	let covered = if delayed {
		first == 0 && rows >= abs_steps
	} else {
		to - first <= rows
	};
	if !covered || steps > abs_steps || values.get(from).is_none() || values.get(to - 1).is_none() {
		return Err(DataError::BadRange);
	}
	let part = DataView::new(raw, step_size, rows, rows - (abs_steps - steps))?;
	part.check_channel(&dest)?;
	match &target.other {
		None => part.check_channel(&source)?,
		Some(other) if to > other.abs_steps() => return Err(DataError::BadRange),
		Some(other) => other.check_channel(&source)?,
	}
	// 書き込み=====================================================================================
	// 元のチャンネルに上書きして、範囲外の点をずれた行に書くときは、書いた値を後で読むことがあるので1点ずつにする
	let block = if target.same && delayed { 1 } else { BLOCK };
	let mut buf = [0.0; BLOCK];
	let mut index = [0usize; BLOCK];
	let mut top = from;
	while top < to {
		let count = (to - top).min(block as i64) as usize;
		let (buf, index) = (&mut buf[..count], &mut index[..count]);
		match &target.other {
			None => DataView::new(raw, step_size, rows, rows)?.read(&source, top - first, false, buf),
			Some(other) => other.read(&source, top, false, buf),
		}
		for ((x, step), now) in buf.iter_mut().zip(index.iter_mut()).zip(top..) {
			let mut row = now;
			if limit.is_out(*x) {
				row = step_index(abs_steps, steps, dest.delay, now, true);
			} else if let Some(value) = values.get(now) {
				*x = value.into();
			}
			*step = (row - first) as usize;
		}
		dest.store(raw, step_size, index.iter().copied().zip(buf.iter().copied()));
		top += count as i64;
	}
	Ok(())
}
