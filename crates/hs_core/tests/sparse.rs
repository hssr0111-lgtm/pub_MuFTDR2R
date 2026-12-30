//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
//	装置		:	MuFTDR2R 時系列データ表示・解析（試験）
//	ファイル名	:	sparse.rs
//	目的		:	欠測の塊を省いた表の試験。同じ内容の密な表と比べる
//	作成		:	2026/12/30	渡辺　裕朗
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
use hs_core::autoline::{self, BandState, Condition, CrossState, Lines};
use hs_core::axis::TimeAxis;
use hs_core::data::{Channel, DataError, DataType, DataView, SPARSE_ROWS, Sparse};
use hs_core::decimate::{DecimateOption, Limit, LimitCond, PlotColumn, decimate};
use hs_core::stat::{self, Part, StatValues};
use hs_core::{filter, hist, integ, resample};

const STEP: usize = 4; // U16 を2チャンネル

// 試験用の乱数(xorshift)。種を固定して、毎回同じ列にする
struct Rand(u64);

impl Rand {
	fn next(&mut self) -> u64 {
		self.0 ^= self.0 << 13;
		self.0 ^= self.0 >> 7;
		self.0 ^= self.0 << 17;
		self.0
	}
	fn below(&mut self, n: i64) -> i64 {
		(self.next() % n as u64) as i64
	}
}

//---------------------------------------------------------------------------------------------------------------------
//	目的:	同じ内容の、密な表と欠測の塊を省いた表
//---------------------------------------------------------------------------------------------------------------------
struct Table {
	dense: Vec<u8>,
	sparse: Vec<u8>,
	chunks: Vec<i64>,
	stored: i64,
	rows: i64,
}

impl Table {
	// held は塊ごとに持つなら true。blank は欠測の行の値
	fn new(rows: usize, held: &[bool], blank: u16) -> Self {
		assert_eq!(held.len(), rows.div_ceil(SPARSE_ROWS));
		let mut rand = Rand(rows as u64 * 31 + u64::from(blank));
		let blank_row: Vec<u8> = [blank, blank].iter().flat_map(|v| v.to_le_bytes()).collect();
		let (mut dense, mut sparse, mut tops) = (Vec::new(), Vec::new(), Vec::new());
		for (i, &keep) in held.iter().enumerate() {
			let len = (rows - i * SPARSE_ROWS).min(SPARSE_ROWS);
			if keep {
				tops.push(Some(sparse.len() / STEP));
				for _ in 0..len {
					for _ in 0..2 {
						let v = (rand.next() % 1000) as u16;
						dense.extend(v.to_le_bytes());
						sparse.extend(v.to_le_bytes());
					}
				}
			} else {
				tops.push(None);
				for _ in 0..len {
					dense.extend(&blank_row);
				}
			}
		}
		let stored = sparse.len() / STEP;
		for _ in 0..SPARSE_ROWS {
			sparse.extend(&blank_row);
		}
		Self {
			dense,
			sparse,
			chunks: tops.iter().map(|t| t.unwrap_or(stored) as i64).collect(),
			stored: stored as i64,
			rows: rows as i64,
		}
	}

	// 密な表と省いた表の組。max_delay は使えるステップ数を決める
	fn views(&self, max_delay: i64, axis: Option<TimeAxis>) -> (DataView<'_>, DataView<'_>) {
		let abs = axis.map_or(self.rows, |a| (a.rows() as f64 * a.steps_per_row()) as i64);
		let steps = abs - max_delay;
		let dense = DataView::with_axis(&self.dense, STEP, abs, steps, axis).unwrap();
		let table = Sparse {
			chunks: &self.chunks,
			stored: self.stored,
		};
		let sparse = DataView::with_sparse(&self.sparse, STEP, abs, steps, axis, Some(table)).unwrap();
		(dense, sparse)
	}
}

// 塊の持ち方の並び。境目、最後の端数、全部欠測、全部持つ、を含む
fn tables() -> Vec<Table> {
	let part = SPARSE_ROWS * 5 + 123;
	let (t, f) = (true, false);
	let mut out = Vec::new();
	// 欠測の値が有効範囲の外(60000)と中(500)
	for blank in [65535, 500] {
		out.push(Table::new(part, &[t, f, t, t, f, f], blank));
		out.push(Table::new(part, &[f, f, t, f, f, t], blank));
		out.push(Table::new(part, &[f; 6], blank));
		out.push(Table::new(part, &[t; 6], blank));
		out.push(Table::new(SPARSE_ROWS * 3, &[f, t, f], blank));
		out.push(Table::new(100, &[f], blank));
	}
	out
}

fn channel(offset: usize, delay: i64) -> Channel {
	Channel {
		data_type: DataType::U16,
		offset,
		bit: 0,
		scale_a: 1.0,
		scale_b: 0.0,
		min_limit: -1.0,
		max_limit: 60000.0,
		delay,
	}
}

// 試す遅れと、使えるステップ数を決める最大の遅れ
fn delays(rows: i64) -> Vec<(i64, i64)> {
	vec![(0, 0), (7, 7), (-3, 3), (4097, 4100), (-4096, 4096), (5, rows + 10)]
}

// 値の並び(有効範囲の外も含む)
fn values(data: &DataView, ch: &Channel, pos: i64, count: i64, correct: bool) -> Vec<f64> {
	let mut out = Vec::new();
	data.for_each_any_value(ch, pos, count, correct, |v| out.push(v));
	out
}

// 表示位置の乱数。塊の境の近くを多くする
fn position(rand: &mut Rand, rows: i64) -> i64 {
	let pos = if rand.below(2) == 0 {
		rand.below(rows / SPARSE_ROWS as i64 + 1) * SPARSE_ROWS as i64 + rand.below(9) - 4
	} else {
		rand.below(rows)
	};
	pos.clamp(0, rows - 1)
}

#[test]
fn reading_matches_dense() {
	let mut rand = Rand(1);
	for table in tables() {
		for (delay, max_delay) in delays(table.rows) {
			let (dense, sparse) = table.views(max_delay, None);
			for offset in [0, 2] {
				let ch = channel(offset, delay);
				for i in 0..60 {
					let correct = i % 2 == 0;
					let pos = if i < 4 { -5 } else { position(&mut rand, table.rows) };
					let count = if i % 5 == 0 {
						table.rows + 20
					} else {
						1 + rand.below(9000)
					};
					let expect = values(&dense, &ch, pos, count, correct);
					assert_eq!(values(&sparse, &ch, pos, count, correct), expect);
					assert_eq!(sparse.value(&ch, pos, correct), dense.value(&ch, pos, correct));
					let (mut a, mut b) = (vec![0.0f32; 700], vec![1.0f32; 700]);
					filter::read(&dense, &ch, pos, &mut a).unwrap();
					filter::read(&sparse, &ch, pos, &mut b).unwrap();
					assert_eq!(a, b);
					filter::read_window(&dense, &ch, pos - 30, &mut a).unwrap();
					filter::read_window(&sparse, &ch, pos - 30, &mut b).unwrap();
					assert_eq!(a, b);
				}
			}
		}
	}
}

// 時間軸の有無と、表示制限の有無で、間引きが一致する
#[test]
fn decimate_matches_dense() {
	let mut rand = Rand(2);
	for table in tables() {
		let axis = TimeAxis::new(2.0, 1.0, 0.0, table.rows).unwrap();
		for axis in [None, Some(axis)] {
			for (delay, max_delay) in delays(table.rows) {
				let (dense, sparse) = table.views(max_delay, axis);
				let steps = dense.steps();
				if steps <= 0 {
					continue;
				}
				let ch = channel(0, delay);
				for i in 0..40 {
					let start = if i % 4 == 0 { 0 } else { position(&mut rand, steps) };
					let end = if i % 4 == 0 {
						steps
					} else {
						start + 1 + rand.below(steps - start)
					};
					let columns = if i % 7 == 0 { 1 } else { 1 + rand.below(300) as usize };
					let limit = |data| Limit {
						data,
						channel: channel(2, delay),
						cond: LimitCond::Less,
						threshold: 300.0,
					};
					let (limit_a, limit_b) = (limit(dense), limit(sparse));
					let option = |limit| DecimateOption {
						limit,
						correct: i % 2 == 0,
						valid_range: i % 3 != 0,
					};
					let use_limit = i % 5 == 1;
					let mut a = vec![PlotColumn::default(); columns];
					let mut b = a.clone();
					decimate(&dense, &ch, start, end, &mut a, &option(use_limit.then_some(&limit_a))).unwrap();
					decimate(&sparse, &ch, start, end, &mut b, &option(use_limit.then_some(&limit_b))).unwrap();
					assert_eq!(a, b, "{start} {end} {columns} {i}");
				}
			}
		}
	}
}

#[test]
fn stat_integ_hist_match_dense() {
	let mut rand = Rand(3);
	for table in tables() {
		for (delay, max_delay) in delays(table.rows) {
			let (dense, sparse) = table.views(max_delay, None);
			let chs = [channel(0, delay), channel(2, 0)];
			for i in 0..20 {
				let correct = i % 2 == 0;
				let pos = if i == 0 { -10 } else { position(&mut rand, table.rows) };
				let steps = if i < 3 { table.rows + 30 } else { rand.below(12000) };
				// 統計
				let run = |data| {
					let (mut v, mut n) = ([StatValues::EMPTY; 2], [0; 2]);
					let parts = [Part { data, pos, steps }];
					stat::add(&parts, |j| Some((0, chs[j])), correct, &mut v, &mut n).unwrap();
					(v, n)
				};
				assert_eq!(run(dense), run(sparse));
				// 積算
				let run = |data| {
					let items = chs.map(|channel| integ::Item {
						source: Some(integ::Source {
							data,
							channel,
							rows: None,
						}),
						low: None,
						high: None,
					});
					let split = integ::Steps::new(&[], &[], 1).unwrap();
					let (mut sums, mut switched) = ([0.0; 2], 0);
					integ::add(&items, pos, 0, steps, correct, &split, &mut switched, &mut sums).unwrap();
					sums
				};
				assert_eq!(run(dense), run(sparse));
				// 2次元頻度
				let run = |data| {
					let axis = |channel| hist::Axis {
						data,
						channel,
						rows: None,
						from: 0.0,
						to: 1000.0,
						tick: 100.0,
						bins: 10,
					};
					let mut counts = [0u32; 100];
					hist::add(&axis(chs[0]), &axis(chs[1]), pos, steps, &mut counts).unwrap();
					counts
				};
				assert_eq!(run(dense), run(sparse));
			}
		}
	}
}

#[test]
fn lines_and_resample_match_dense() {
	for table in tables() {
		let axis = TimeAxis::new(2.0, 1.0, 0.0, table.rows).unwrap();
		for axis in [None, Some(axis)] {
			for (delay, max_delay) in delays(table.rows) {
				let (dense, sparse) = table.views(max_delay, axis);
				let end = dense.steps();
				if end <= 0 {
					continue;
				}
				let ch = channel(0, delay);
				let run = |data: &DataView| {
					let (mut cross, mut band) = ([0; 4000], [0; 4000]);
					let mut state = CrossState {
						last: -1,
						enable: 1,
						up: 1,
						..Default::default()
					};
					let mut lines = Lines::new(&[], &mut cross);
					autoline::cross(
						data,
						&ch,
						(0, end),
						true,
						Condition::Cross,
						800.0,
						2,
						&mut state,
						&mut lines,
					)
					.unwrap();
					let mut state = BandState {
						last: -1,
						..Default::default()
					};
					let mut lines = Lines::new(&[], &mut band);
					autoline::band(
						data,
						&ch,
						(0, end),
						true,
						Condition::Cross,
						490.0,
						510.0,
						&mut state,
						&mut lines,
					)
					.unwrap();
					(cross, band)
				};
				assert!(run(&dense) == run(&sparse));
			}
		}
		// 周波数の変換
		let (dense, sparse) = table.views(0, None);
		let chs = [channel(0, 0), channel(2, 0)];
		for ratio in [1.0f32, 2.0, 0.75, 3.3] {
			let steps = (table.rows as f64 / f64::from(ratio)) as usize;
			let mut a = vec![0u8; steps * STEP];
			let mut b = a.clone();
			resample::resample(&dense, &chs, ratio, 0, &mut a).unwrap();
			resample::resample(&sparse, &chs, ratio, 0, &mut b).unwrap();
			assert!(a == b);
		}
	}
}

// 塊の表が合わなければ、参照を作れない
#[test]
fn broken_table() {
	let table = Table::new(SPARSE_ROWS * 2 + 10, &[true, false, true], 1);
	let (rows, stored) = (table.rows, table.stored);
	let make = |raw: &[u8], chunks: &[i64], stored| {
		let table = Sparse { chunks, stored };
		DataView::with_sparse(raw, STEP, rows, rows, None, Some(table)).map(|_| ())
	};
	let good = &table.chunks;
	let bad = Err(DataError::BadLayout);
	assert_eq!(make(&table.sparse, good, stored), Ok(()));
	assert_eq!(make(&table.sparse, &good[..2], stored), bad);
	assert_eq!(make(&table.sparse, &[good[0], good[1], good[2], stored], stored), bad);
	assert_eq!(make(&table.sparse, good, -1), bad);
	assert_eq!(make(&table.sparse, good, stored + SPARSE_ROWS as i64), bad);
	assert_eq!(make(&table.sparse[..table.sparse.len() - STEP], good, stored), bad);
	assert_eq!(make(&table.sparse[..stored as usize * STEP], good, stored), bad);
	// 負、持っている行の外にはみ出す塊、欠測の行の先頭でない欠測の塊、大きすぎる番号
	for top in [-1, stored - 1, stored + 1, i64::MAX] {
		for i in 0..good.len() {
			let mut chunks = good.clone();
			chunks[i] = top;
			// 最後の端数の塊は、持っている行の中に収まれば正しい
			let fits = i == 2 && top >= 0 && top < stored && stored - top >= 10;
			assert_eq!(make(&table.sparse, &chunks, stored).is_ok(), fits, "{i} {top}");
		}
	}
}
