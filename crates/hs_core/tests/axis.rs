//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
//	装置		:	MuFTDR2R 時系列データ表示・解析（試験）
//	ファイル名	:	axis.rs
//	目的		:	周波数の違うグループの表の計算の試験。1点ずつの素朴な計算と比べる
//	作成		:	2026/12/29	渡辺　裕朗
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
use hs_core::autoline::{self, BandState, Condition, CrossState, Lines};
use hs_core::axis::TimeAxis;
use hs_core::data::{Channel, DataType, DataView};
use hs_core::decimate::{DecimateOption, PlotColumn, decimate};
use hs_core::hist::{self, Axis};
use hs_core::integ::{self, Item, Source, Steps};
use hs_core::stat::{self, Part, StatValues};

// 時間軸の組。比が割り切れない、ずれが正と負、行が位置 0 より前に始まる、を含む
fn axes() -> [TimeAxis; 5] {
	[
		(5.0, 1.0, 0.0),
		(5.0, 2.0, 0.33),
		(5.0, 2.0, -1.7),
		(7.0, 3.0, -0.7),
		(100.0, 33.0, -4.0),
	]
	.map(|(num, den, offset)| TimeAxis::new(num, den, offset, 40).unwrap())
}

// 換算なしの U8 のチャンネル
fn channel(delay: i64) -> Channel {
	Channel {
		data_type: DataType::U8,
		offset: 0,
		bit: 0,
		scale_a: 1.0,
		scale_b: 0.0,
		min_limit: 10.0,
		max_limit: 240.0,
		delay,
	}
}

// 40行の記録値
fn rows() -> Vec<u8> {
	(0..40u32).map(|i| (i * i * 7 % 251) as u8).collect()
}

const STEPS: i64 = 80;

// 行の対応。どの位置でも、始まる位置が pos 以下の最後の行
#[test]
fn rows_match_naive() {
	for axis in axes() {
		for pos in -20..200 {
			let naive = (0..40).rev().find(|&r| axis.row_start(r) <= pos).unwrap_or(0);
			assert_eq!(axis.row_at(pos), naive);
			let naive = (0..40).find(|&r| axis.row_start(r).max(0) >= pos).unwrap_or(40);
			assert_eq!(axis.row_from(pos), naive, "{pos}");
		}
		for pos in [i64::MIN, i64::MAX] {
			assert!((0..40).contains(&axis.row_at(pos)));
		}
	}
	for (num, den, offset, rows) in [
		(0.0, 1.0, 0.0, 1),
		(1.0, 2.0, 0.0, 1),
		(1.0, 1.0, f64::NAN, 1),
		(1.0, 1.0, 0.0, 0),
		(2.0, 1.0, 1.0, 1),
	] {
		assert!(TimeAxis::new(num, den, offset, rows).is_err());
	}
}

// 続けて読んだ値も、1点ずつ読んだ値も、共通の時間軸に引き伸ばした表と同じ
#[test]
fn values_match_expanded() {
	let raw = rows();
	for axis in axes() {
		let flat: Vec<u8> = (0..STEPS).map(|p| raw[axis.row_at(p) as usize]).collect();
		let flat = DataView::new(&flat, 1, STEPS, STEPS - 7).unwrap();
		let data = DataView::with_axis(&raw, 1, STEPS, STEPS - 7, Some(axis)).unwrap();
		for (delay, correct) in [(0, false), (0, true), (4, true), (-3, true)] {
			let ch = channel(delay);
			for (pos, steps) in [(-5, 100), (0, 80), (3, 1), (77, 9)] {
				let sum = |data| {
					let (mut values, mut counts) = ([StatValues::EMPTY], [0]);
					let part = Part { data, pos, steps };
					stat::add(&[part], |_| Some((0, ch)), correct, &mut values, &mut counts).unwrap();
					(values, counts)
				};
				assert_eq!(sum(data), sum(flat));
			}
			for pos in -5..90 {
				assert_eq!(data.value(&ch, pos, correct), flat.value(&ch, pos, correct));
			}
		}
		assert!(DataView::with_axis(&raw[1..], 1, STEPS, STEPS, Some(axis)).is_err());
	}
}

// 間引きは、始まる位置が列に入る行だけを数える
#[test]
fn decimate_counts_rows() {
	let raw = rows();
	for axis in axes() {
		let data = DataView::with_axis(&raw, 1, STEPS, STEPS, Some(axis)).unwrap();
		let ch = channel(0);
		for columns in [1, 3, 17, 80, 200] {
			let mut out = vec![PlotColumn::default(); columns];
			decimate(&data, &ch, 0, STEPS, &mut out, &DecimateOption::default()).unwrap();
			for (i, col) in out.iter().enumerate() {
				let (from, to) = (
					i as i64 * STEPS / columns as i64,
					(i as i64 + 1) * STEPS / columns as i64,
				);
				let values: Vec<f64> = (0..40)
					.filter(|&r| (from..to).contains(&axis.row_start(r).max(0)))
					.map(|r| f64::from(raw[r as usize]))
					.filter(|&x| x > 10.0 && x < 240.0)
					.collect();
				assert_eq!(col.valid, values.len() as i64);
				if !values.is_empty() {
					assert_eq!(col.min, values.iter().copied().fold(f64::MAX, f64::min));
					assert_eq!(col.max, values.iter().copied().fold(f64::MIN, f64::max));
				}
			}
		}
		// 行が1つも始まらない範囲を1列にすると、表示している行を数える
		let start = axis.row_start(5) + 1;
		let mut out = [PlotColumn::default()];
		let option = DecimateOption {
			valid_range: false,
			..Default::default()
		};
		decimate(&data, &ch, start, start + 1, &mut out, &option).unwrap();
		if axis.row_from(start) == axis.row_from(start + 1) {
			assert_eq!((out[0].valid, out[0].min), (1, f64::from(raw[5])));
		}
	}
}

// 統計は、表ごとに長さが違ってもよい
#[test]
fn stat_of_two_tables() {
	let (short, long) = (rows(), vec![20u8; 200]);
	let part = |raw, pos, steps| {
		let n = <[u8]>::len(raw) as i64;
		Part {
			data: DataView::new(raw, 1, n, n).unwrap(),
			pos,
			steps,
		}
	};
	let parts = [part(&long, 0, 200), part(&short, 3, 30)];
	let (mut values, mut counts) = ([StatValues::EMPTY; 2], [0; 2]);
	let channels = [(1, channel(0)), (0, channel(0))];
	stat::add(&parts, |i| Some(channels[i]), true, &mut values, &mut counts).unwrap();
	let expected: Vec<f64> = short[3..33]
		.iter()
		.map(|&x| f64::from(x))
		.filter(|&x| x > 10.0 && x < 240.0)
		.collect();
	assert_eq!(
		(counts[0], values[0].sum),
		(expected.len() as i64, expected.iter().sum())
	);
	assert_eq!((counts[1], values[1].sum), (200, 4000.0));
}

// 積算は、行の始まる位置の区分に足し、1行の長さを掛ける
#[test]
fn integ_scales_rows() {
	let raw = rows();
	for axis in axes() {
		let source = Source {
			data: DataView::new(&raw, 1, 40, 40).unwrap(),
			channel: channel(0),
			rows: Some(axis),
		};
		let item = Item {
			source: Some(source),
			low: None,
			high: None,
		};
		let steps = Steps::new(&[0, 21], &[0, 1], 3).unwrap();
		for chunk in [1, 13, 100] {
			let (mut sums, mut switched, mut top) = ([0.0; 3], 0, 0);
			while top < 70 {
				let n = chunk.min(70 - top);
				integ::add(&[item], 5, top, n, true, &steps, &mut switched, &mut sums).unwrap();
				top += n;
			}
			integ::scale_rows(&[item], &mut sums);
			let naive = |from: i64, to: i64| {
				let rows = (0..40).filter(|&r| (from..to).contains(&axis.row_start(r).max(0)));
				let ch = channel(0);
				let values = rows.map(|r| f64::from(raw[r as usize]));
				let valid = values.filter(|&x| x > ch.min_limit && x < ch.max_limit);
				valid.sum::<f64>() * axis.steps_per_row()
			};
			assert_eq!(sums, [naive(5, 75), naive(5, 26), naive(26, 75)]);
		}
	}
}

// 2次元頻度は、行の番号で数え、ほかの表は行の始まる位置で読む
#[test]
fn hist_counts_rows() {
	let raw = rows();
	let flat: Vec<u8> = (0..STEPS as u8).collect();
	for axis in axes() {
		let make = |data, rows| Axis {
			data,
			channel: Channel {
				min_limit: -1.0,
				max_limit: 256.0,
				..channel(0)
			},
			rows,
			from: 0.0,
			to: 256.0,
			tick: 32.0,
			bins: 8,
		};
		let x = make(DataView::new(&raw, 1, 40, 40).unwrap(), None);
		let y = make(DataView::new(&flat, 1, STEPS, STEPS).unwrap(), Some(axis));
		let (from, to) = (axis.row_from(0), axis.row_from(STEPS));
		let (mut counts, mut naive) = ([0; 64], [0; 64]);
		hist::add(&x, &y, from, to - from, &mut counts).unwrap();
		for r in from..to {
			let pos = axis.row_start(r).max(0);
			naive[pos as usize / 32 * 8 + usize::from(raw[r as usize]) / 32] += 1;
		}
		assert_eq!(counts, naive);
	}
}

// 線の検索は、行の始まる位置だけを調べる。戻値は次の行
#[test]
fn lines_at_row_starts() {
	let raw: Vec<u8> = (0..40).map(|i| if i % 10 < 5 { 20 } else { 100 }).collect();
	for axis in axes() {
		let data = DataView::with_axis(&raw, 1, STEPS, STEPS, Some(axis)).unwrap();
		let visible: Vec<i64> = (0..40).filter(|&r| axis.row_start(r) < STEPS).collect();
		let start = |r: i64| axis.row_start(r).max(0);
		let mut out = [0; 50];
		let mut state = CrossState {
			last: -1,
			up: 1,
			enable: 1,
			..Default::default()
		};
		let mut lines = Lines::new(&[], &mut out);
		let next = autoline::cross(
			&data,
			&channel(0),
			(0, STEPS),
			true,
			Condition::Cross,
			50.0,
			1,
			&mut state,
			&mut lines,
		);
		let n = lines.len();
		assert_eq!(next, Ok(visible.len() as i64));
		let expected: Vec<i64> = visible
			.iter()
			.filter(|&&r| r > 0 && r % 5 == 0)
			.map(|&r| start(r))
			.collect();
		assert_eq!(out[..n], expected);

		// 範囲に入った行と、出る直前の行
		let mut state = BandState {
			last: -1,
			..Default::default()
		};
		let mut lines = Lines::new(&[], &mut out);
		autoline::band(
			&data,
			&channel(0),
			(0, STEPS),
			true,
			Condition::Cross,
			90.0,
			110.0,
			&mut state,
			&mut lines,
		)
		.unwrap();
		let n = lines.len();
		let edge = |r: &&i64| **r % 10 == 5 || (**r % 10 == 9 && **r + 1 < visible.len() as i64);
		let expected: Vec<i64> = visible.iter().filter(edge).map(|&r| start(r)).collect();
		assert_eq!(out[..n], expected);
	}
}
