//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
//	装置		:	MuFTDR2R 時系列データ表示・解析（データ・計算）
//	ファイル名	:	decimate.rs
//	目的		:	時系列グラフ用の間引き。列ごとの最小、最大、平均を求め、1点だけのスパイクも残す
//	作成		:	2026/12/26	渡辺　裕朗
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
use crate::axis::TimeAxis;
use crate::data::{Channel, DataError, DataView, ReaderVisitor};

//---------------------------------------------------------------------------------------------------------------------
//	目的:	1列分の集計結果。C++版の HsPlotColumn と同じ並び
//---------------------------------------------------------------------------------------------------------------------
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PlotColumn {
	pub min: f64,   // 最小
	pub max: f64,   // 最大
	pub avg: f64,   // 平均
	pub valid: i64, // 有効な点の数。0 なら他は 0
}

//---------------------------------------------------------------------------------------------------------------------
//	目的:	表示制限の条件。「値 ? 閾値」が成り立つ位置を描かない
//---------------------------------------------------------------------------------------------------------------------
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LimitCond {
	Equal,
	GreaterEqual,
	Greater,
	Less,
	LessEqual,
	Never, // 知らない番号。どの位置も制限しない
}

impl LimitCond {
	// CHsDispLimit::m_nCond の番号から得る。番号の並びは「閾値 と 値」の比較なので、向きが逆になる
	pub fn from_code(code: i32) -> Self {
		match code {
			0 => Self::Equal,
			1 => Self::GreaterEqual,
			2 => Self::Greater,
			3 => Self::Less,
			4 => Self::LessEqual,
			_ => Self::Never,
		}
	}
}

//---------------------------------------------------------------------------------------------------------------------
//	目的:	表示制限
//---------------------------------------------------------------------------------------------------------------------
#[derive(Clone, Copy, Debug)]
pub struct Limit<'a> {
	pub data: DataView<'a>, // 評価するチャンネルの表。間引くチャンネルとは、グループが違うことがある
	pub channel: Channel,   // 評価するチャンネル
	pub cond: LimitCond,    // 条件
	pub threshold: f64,     // 閾値
}

impl Limit<'_> {
	// 指定の位置の値が有効で、条件に当たれば true
	fn is_limited(&self, pos: i64, correct: bool) -> bool {
		self.data
			.value(&self.channel, pos, correct)
			.is_some_and(|value| match self.cond {
				LimitCond::Equal => value == self.threshold,
				LimitCond::GreaterEqual => value >= self.threshold,
				LimitCond::Greater => value > self.threshold,
				LimitCond::Less => value < self.threshold,
				LimitCond::LessEqual => value <= self.threshold,
				LimitCond::Never => false,
			})
	}
}

//---------------------------------------------------------------------------------------------------------------------
//	目的:	間引きの条件
//---------------------------------------------------------------------------------------------------------------------
#[derive(Clone, Copy, Debug)]
pub struct DecimateOption<'a> {
	pub limit: Option<&'a Limit<'a>>, // 表示制限。当たる位置は無効値と同じ扱いにする
	pub correct: bool,                // true:遅れの補正をする
	pub valid_range: bool,            // false:有効範囲の外の値も集計する(表示制限がないときだけ)
}

impl Default for DecimateOption<'_> {
	fn default() -> Self {
		Self {
			limit: None,
			correct: true,
			valid_range: true,
		}
	}
}

//---------------------------------------------------------------------------------------------------------------------
//	目的:	1列分の集計
//---------------------------------------------------------------------------------------------------------------------
#[derive(Clone, Copy)]
struct Accum {
	min: f64,   // 最小
	max: f64,   // 最大
	sum: f64,   // 合計
	valid: i64, // 有効な点の数
}

impl Accum {
	const EMPTY: Self = Self {
		min: f64::INFINITY,
		max: f64::NEG_INFINITY,
		sum: 0.0,
		valid: 0,
	};

	//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
	// [関数]	Accum::add
	// [機能]	値を集計に加える
	// [引数]	value	: 値。非数ではないこと
	//			repeat	: この値が続く個数
	// [戻値]	なし
	// [備考]	f64::min は 0 と -0 の選び方が決まっていないので、C++版と同じ比較で書く
	//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
	#[inline(always)]
	fn add(&mut self, value: f64, repeat: i64) {
		self.min = if value < self.min { value } else { self.min };
		self.max = if value > self.max { value } else { self.max };
		self.sum += value * repeat as f64;
		self.valid += repeat;
	}

	// 列の結果にする。有効な点がなければ、すべて 0
	fn finish(self) -> PlotColumn {
		if self.valid > 0 {
			PlotColumn {
				min: self.min,
				max: self.max,
				avg: self.sum / self.valid as f64,
				valid: self.valid,
			}
		} else {
			PlotColumn::default()
		}
	}
}

//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
// [関数]	column_ranges
// [機能]	[start, end) を columns 列に等分した、列ごとの範囲を順に返す
// [引数]	start	: 最初の位置
//			end		: 最後の次の位置
//			columns	: 列の数。1 以上
// [戻値]	(列の最初の位置, 列の最後の次の位置) の列挙
// [備考]	列の境目 i*N/columns は、N を商と余りに分けて桁あふれを避ける
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
fn column_ranges(start: i64, end: i64, columns: i32) -> impl Iterator<Item = (i64, i64)> {
	let columns = i64::from(columns);
	let (quot, rem) = ((end - start) / columns, (end - start) % columns);
	let edge = move |n: i64| start + n * quot + n * rem / columns;
	(0..columns).map(move |i| (edge(i), edge(i + 1)))
}

//---------------------------------------------------------------------------------------------------------------------
//	目的:	表示制限のない場合の集計。端に丸められる区間はまとめて数え、残りを1点ずつ調べる
//---------------------------------------------------------------------------------------------------------------------
struct Scan<'a, S> {
	data: DataView<'a>, // 表
	channel: Channel,   // 対象のチャンネル
	start: i64,         // 表示範囲の最初の位置
	end: i64,           // 表示範囲の最後の次の位置
	columns: i32,       // 列の数
	delay: i64,         // 遅れの補正のステップ数
	head_end: i64,      // これより前の表示位置は、全データの最後のステップ
	tail_start: i64,    // これ以降の表示位置は、表示範囲の最後のステップ
	head_step: usize,   // head_end より前で読むステップ
	tail_step: usize,   // tail_start 以降で読むステップ
	min_limit: f64,     // 有効範囲の下限(この値は含まない)
	max_limit: f64,     // 有効範囲の上限(この値は含まない)
	sink: S,            // 列の結果の渡し先
}

impl<S: FnMut(PlotColumn)> ReaderVisitor for Scan<'_, S> {
	type Output = ();

	//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
	// [関数]	Scan::visit
	// [機能]	列ごとに集計して、結果を sink に渡す
	// [引数]	size	: 値のbyte数
	//			read	: 値を読む関数
	// [戻値]	なし
	// [備考]	型ごとに展開される
	//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
	fn visit<F: Fn(&[u8]) -> f64>(mut self, size: usize, read: F) {
		let (lo, hi) = (self.min_limit, self.max_limit);
		let data = self.data;
		let stride = data.step_size();
		// 疎な表の欠測の行の値が数えないものなら、欠測の塊は飛ばす
		let skip = data
			.blank_value(&self.channel)
			.is_some_and(|value| !(value > lo && value < hi));
		let offset = self.channel.offset;
		// 端のステップの値を、丸められる個数だけ加える
		let add_edge = |acc: &mut Accum, step: usize, repeat: i64| {
			let value = read(&data.span((step, 1), offset, size)[..size]);
			if value > lo && value < hi {
				acc.add(value, repeat);
			}
		};
		for (first, next) in column_ranges(self.start, self.end, self.columns) {
			let mut acc = Accum::EMPTY;
			// 遅れの補正で先頭側の端に丸められる区間-----------------------------------------------
			let head = next.min(self.head_end) - first;
			if head > 0 {
				add_edge(&mut acc, self.head_step, head);
			}
			// 丸めのない区間-----------------------------------------------------------------------
			let mid_top = first.max(self.head_end);
			let mid = next.min(self.tail_start) - mid_top;
			if mid > 0 {
				// 密な表は1回で、疎な表は並んでいる行ごとに調べる
				let top = (mid_top + self.delay) as usize;
				for run in data.runs(top, top + mid as usize) {
					if skip && data.is_blank(run.0) {
						continue;
					}
					// 最後の1点は size byte しかないので、chunks で区切る。途中の値はローカル変数に写す
					let mut part = acc;
					for p in data.span(run, offset, size).chunks(stride) {
						let value = read(p);
						if value > lo && value < hi {
							part.add(value, 1);
						}
					}
					acc = part;
				}
			}
			// 末尾側の端に丸められる区間-----------------------------------------------------------
			let tail = next - first.max(self.tail_start);
			if tail > 0 {
				add_edge(&mut acc, self.tail_step, tail);
			}
			(self.sink)(acc.finish());
		}
	}
}

//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
// [関数]	decimate_rows
// [機能]	共通の時間軸でないグループのチャンネルの集計。始まる位置が列に入る行(元の点)だけを数える
// [引数]	axis	: 表の行の時間軸
//			ほかは decimate_with と同じ(範囲は確かめた後)
// [戻値]	表示制限のチャンネルが不正ならエラー(sink は1回も呼ばない)
// [備考]	列の区切りは、ほかのチャンネルと同じ位置。全体を1列にするとき(軸の範囲を求めるとき)に
//			行が1つも始まらなければ、表示している行を数える
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
#[allow(clippy::too_many_arguments)]
fn decimate_rows(
	data: &DataView,
	axis: &TimeAxis,
	ch: &Channel,
	start: i64,
	end: i64,
	columns: i32,
	option: &DecimateOption,
	mut sink: impl FnMut(PlotColumn),
) -> Result<(), DataError> {
	if let Some(limit) = option.limit {
		limit.data.check_channel(&limit.channel)?;
	}
	let delay = if option.correct { ch.delay } else { 0 };
	let (lo, hi) = if option.valid_range || option.limit.is_some() {
		(ch.min_limit, ch.max_limit)
	} else {
		(f64::NEG_INFINITY, f64::INFINITY)
	};
	// 疎な表の欠測の行の値が数えないものなら、欠測の塊は飛ばす
	let skip = data.blank_value(ch).is_some_and(|value| !(value > lo && value < hi));
	let mut row = axis.row_from(start + delay);
	for (_, next) in column_ranges(start, end, columns) {
		let mut row_end = axis.row_from(next + delay);
		if columns == 1 && row >= row_end {
			row = axis.row_at(start + delay);
			row_end = row + 1;
		}
		let mut acc = Accum::EMPTY;
		// 密な表は1回で、疎な表は並んでいる行ごとに読む。row_end が row より手前なら何もしない
		for (first, count) in data.runs(row as usize, row_end as usize) {
			if skip && data.is_blank(first) {
				continue;
			}
			let mut now = first as i64;
			data.for_each_row(ch, (now, now + count as i64), |value| {
				if value > lo && value < hi {
					let pos = |limit: &Limit| limit.is_limited((axis.row_start(now) - delay).max(0), option.correct);
					if !option.limit.is_some_and(pos) {
						acc.add(value, 1);
					}
				}
				now += 1;
			});
		}
		row = row.max(row_end);
		sink(acc.finish());
	}
	Ok(())
}

//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
// [関数]	decimate_with
// [機能]	表示位置 [start, end) を columns 列に等分し、列ごとの最小、最大、平均を順に sink へ渡す
//			全部の点を調べるので、1点だけのスパイクも最小か最大に必ず残る
// [引数]	data	: 対象のデータ
//			ch		: チャンネル
//			start	: 表示範囲の最初の位置
//			end		: 表示範囲の最後の次の位置
//			columns	: 列の数
//			option	: 間引きの条件
//			sink	: 列の結果を受け取る関数。columns 回呼ぶ
// [戻値]	引数が不正ならエラー(sink は1回も呼ばない)
// [備考]	値と有効判定は DataView::value と同じ
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
pub fn decimate_with(
	data: &DataView,
	ch: &Channel,
	start: i64,
	end: i64,
	columns: i32,
	option: &DecimateOption,
	mut sink: impl FnMut(PlotColumn),
) -> Result<(), DataError> {
	// 条件チェック=================================================================================
	if columns <= 0 || start < 0 || start >= end || end > data.steps() {
		return Err(DataError::BadRange);
	}
	data.check_channel(ch)?;
	// 共通の時間軸でないグループのチャンネルは、元の点を集計する===================================
	if let Some(axis) = data.axis() {
		return decimate_rows(data, &axis, ch, start, end, columns, option, sink);
	}
	// 表示制限がある場合。1点ずつ判定するので遅い==================================================
	if let Some(limit) = option.limit {
		limit.data.check_channel(&limit.channel)?;
		for (first, next) in column_ranges(start, end, columns) {
			let mut acc = Accum::EMPTY;
			for pos in first..next {
				if let Some(value) = data.value(ch, pos, option.correct)
					&& !limit.is_limited(pos, option.correct)
				{
					acc.add(value, 1);
				}
			}
			sink(acc.finish());
		}
		return Ok(());
	}
	// 表示制限がない場合。位置の丸め方は DataView::value と同じ====================================
	let delay = if option.correct { ch.delay } else { 0 };
	let head_end = (-delay).max(0);
	let row_end = data.steps() + delay.max(0);
	let no_limit = (f64::NEG_INFINITY, f64::INFINITY);
	let (min_limit, max_limit) = if option.valid_range {
		(ch.min_limit, ch.max_limit)
	} else {
		no_limit
	};
	ch.with_reader(Scan {
		data: *data,
		channel: *ch,
		start,
		end,
		columns,
		delay,
		head_end,
		tail_start: head_end.max(row_end - delay),
		head_step: (data.abs_steps() - 1) as usize,
		tail_step: (row_end - 1) as usize,
		min_limit,
		max_limit,
		sink,
	});
	Ok(())
}

//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
// [関数]	decimate
// [機能]	decimate_with の結果を配列に入れる。列の数は配列の長さ
// [引数]	data	: 対象のデータ
//			ch		: チャンネル
//			start	: 表示範囲の最初の位置
//			end		: 表示範囲の最後の次の位置
//			out		: 出力先
//			option	: 間引きの条件
// [戻値]	引数が不正ならエラー(out は変えない)
// [備考]	なし
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
pub fn decimate(
	data: &DataView,
	ch: &Channel,
	start: i64,
	end: i64,
	out: &mut [PlotColumn],
	option: &DecimateOption,
) -> Result<(), DataError> {
	let columns = i32::try_from(out.len()).map_err(|_| DataError::BadRange)?;
	let mut slots = out.iter_mut();
	decimate_with(data, ch, start, end, columns, option, |column| {
		if let Some(slot) = slots.next() {
			*slot = column;
		}
	})
}
