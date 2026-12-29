//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
//	装置		:	MuFTDR2R 時系列データ表示・解析（試験）
//	ファイル名	:	decimate.rs
//	目的		:	間引きの試験。1点ずつ読む素朴な計算と比べる
//	作成		:	2026/12/26	渡辺　裕朗
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
use hs_core::data::{Channel, DataError, DataType, DataView};
use hs_core::decimate::{DecimateOption, Limit, LimitCond, PlotColumn, decimate};

const F32_MAX: f64 = f32::MAX as f64;

// 試験用の乱数(xorshift)。種を固定して、毎回同じ列にする
struct Rand(u64);

impl Rand {
	fn next(&mut self) -> u64 {
		self.0 ^= self.0 << 13;
		self.0 ^= self.0 >> 7;
		self.0 ^= self.0 << 17;
		self.0
	}
}

// 換算なし、有効範囲は float の全域のチャンネル
fn channel(data_type: DataType, offset: usize) -> Channel {
	Channel {
		data_type,
		offset,
		bit: 0,
		scale_a: 1.0,
		scale_b: 0.0,
		min_limit: -F32_MAX,
		max_limit: F32_MAX,
		delay: 0,
	}
}

//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
// [関数]	check
// [機能]	間引きの結果が、DataView::value を1点ずつ呼んだ計算と一致することを確かめる
// [引数]	data		: 対象のデータ
//			ch			: チャンネル
//			start, end	: 範囲
//			columns		: 列の数
//			option		: 間引きの条件。valid_range は true であること
// [戻値]	なし
// [備考]	平均は、端の区間をまとめて加えるので、相対誤差 1e-12 まで許す
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
fn check(data: &DataView, ch: &Channel, start: i64, end: i64, columns: usize, option: &DecimateOption) {
	let mut out = vec![
		PlotColumn {
			min: 1.0,
			max: 2.0,
			avg: 3.0,
			valid: -1
		};
		columns
	];
	decimate(data, ch, start, end, &mut out, option).unwrap();
	let (count, n) = (end - start, columns as i64);
	for (i, col) in out.iter().enumerate() {
		let i = i as i64;
		let values: Vec<f64> = (start + i * count / n..start + (i + 1) * count / n)
			.filter(|&pos| {
				// 表示制限は「値 < 閾値」だけを試す
				option.limit.is_none_or(|l| {
					l.data
						.value(&l.channel, pos, option.correct)
						.is_none_or(|v| v >= l.threshold)
				})
			})
			.filter_map(|pos| data.value(ch, pos, option.correct))
			.collect();
		let place = format!("{:?} [{start},{end}) 列 {i}/{columns}", ch.data_type);
		assert_eq!(col.valid, values.len() as i64, "{place}");
		if values.is_empty() {
			assert_eq!(*col, PlotColumn::default(), "{place}");
			continue;
		}
		let min = values.iter().copied().fold(f64::INFINITY, f64::min);
		let max = values.iter().copied().fold(f64::NEG_INFINITY, f64::max);
		let avg = values.iter().sum::<f64>() / values.len() as f64;
		assert!(col.min == min && col.max == max, "{place}");
		assert!((col.avg - avg).abs() <= 1e-12 * min.abs().max(max.abs()), "{place}");
	}
}

// 全部の型、遅れ、有効範囲、表示制限の組合せ
#[test]
fn all_types_match_naive() {
	const STEPS: i64 = 257;
	const CODES: [i32; 13] = [4, 5, 0, 1, 2, 3, 6, 7, 13, 14, 10, 11, 12];
	let types = CODES.map(|code| DataType::from_code(code).unwrap());
	let step_size: usize = types.iter().map(|t| t.size()).sum();

	// 乱数の記録値。実数型は、普通の大きさの値と非数、無限大にする---------------------------------
	let mut rand = Rand(12345);
	let mut raw: Vec<u8> = (0..step_size * STEPS as usize)
		.map(|_| (rand.next() >> 32) as u8)
		.collect();
	for (s, step) in raw.chunks_exact_mut(step_size).enumerate() {
		let value = (rand.next() % 20001) as f64 / 100.0 - 100.0;
		let (f, d) = match s {
			_ if s % 13 == 0 => (f32::NEG_INFINITY, f64::NAN),
			_ if s % 11 == 0 => (f32::NAN, f64::INFINITY),
			_ => (value as f32, value),
		};
		step[14..18].copy_from_slice(&f.to_le_bytes());
		step[18..26].copy_from_slice(&d.to_le_bytes());
	}

	// 遅れの組合せごと。steps は、正と負の遅れの最大を除いた数-------------------------------------
	for delays in [[0, 0, 0], [0, 3, 17], [0, -3, -17], [20, -30, 1], [120, -120, 0]] {
		let front = delays.iter().copied().max().unwrap().max(0);
		let back = -delays.iter().copied().min().unwrap().min(0);
		let data = DataView::new(&raw, step_size, STEPS, STEPS - front - back).unwrap();
		let mut offset = 0;
		let mut channels = Vec::new();
		for t in types {
			for bit in 0..if t.is_bit() { t.size() as u32 * 8 } else { 1 } {
				let n = channels.len();
				let scale_a = [1.0, -0.37, 0.001][n % 3];
				channels.push(Channel {
					bit,
					scale_a,
					scale_b: 0.25,
					delay: delays[n % 3],
					..channel(t, offset)
				});
			}
			offset += t.size();
		}
		let limit = Limit {
			data,
			channel: channels[0],
			cond: LimitCond::Less,
			threshold: 100.0,
		};
		for mut ch in channels {
			for narrow in [false, true] {
				if narrow {
					(ch.min_limit, ch.max_limit) = (-20.0, 40.0);
				}
				for limit in [None, Some(&limit)] {
					for correct in [true, false] {
						let option = DecimateOption {
							limit,
							correct,
							valid_range: true,
						};
						let n = data.steps();
						for columns in [1, 2, 7, 64, n - 1, n, n + 1, 2 * n + 3] {
							check(&data, &ch, 0, n, columns as usize, &option);
						}
						for (start, end) in [(1, n - 1), (n / 3, n / 2), (0, 1), (n - 1, n)] {
							check(&data, &ch, start, end, 1, &option);
							check(&data, &ch, start, end, 5, &option);
						}
					}
				}
			}
		}
	}
}

// 接点の型のビットの順番。先頭のbyteの最下位が 0 番ではないものがある
#[test]
fn bit_order() {
	let raw = [0x01u8, 0x00, 0x00, 0x00];
	let data = DataView::new(&raw, 4, 1, 1).unwrap();
	for (data_type, on) in [(DataType::B8, 0), (DataType::B16, 8), (DataType::B32, 24)] {
		for bit in 0..data_type.size() as u32 * 8 {
			let expected = if bit == on { 1.0 } else { 0.0 };
			assert_eq!(
				data.value(
					&Channel {
						bit,
						..channel(data_type, 0)
					},
					0,
					true
				),
				Some(expected)
			);
		}
	}
}

// 平坦なデータの1点だけのスパイクが、必ずどれか1列だけに現れる
#[test]
fn spike_is_kept() {
	const STEPS: usize = 5003;
	let mut words = vec![1000u16; STEPS];
	for (n, pos) in [0, 1, 1667, 2501, 2502, STEPS - 2, STEPS - 1].into_iter().enumerate() {
		let spike = if n % 2 == 0 { 60000 } else { 1 };
		words[pos] = spike;
		let raw: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
		words[pos] = 1000;
		let data = DataView::new(&raw, 2, STEPS as i64, STEPS as i64).unwrap();
		for columns in (1..=4000).step_by(7).chain([2, 640, 1920, 4000]) {
			let mut out = vec![PlotColumn::default(); columns];
			decimate(
				&data,
				&channel(DataType::U16, 0),
				0,
				STEPS as i64,
				&mut out,
				&DecimateOption::default(),
			)
			.unwrap();
			let value = f64::from(spike);
			assert_eq!(out.iter().filter(|c| c.min == value || c.max == value).count(), 1);
			assert_eq!(out.iter().map(|c| c.valid).sum::<i64>(), STEPS as i64);
		}
	}
}

// valid_range が false なら、有効範囲の外も集計する。非数と無限大は除く
#[test]
fn out_of_valid_range() {
	let raw: Vec<u8> = [1.0, 500.0, f64::NAN, f64::INFINITY]
		.iter()
		.flat_map(|v: &f64| v.to_le_bytes())
		.collect();
	let data = DataView::new(&raw, 8, 4, 4).unwrap();
	let ch = Channel {
		max_limit: 100.0,
		..channel(DataType::R64, 0)
	};
	let mut out = [PlotColumn::default()];
	decimate(&data, &ch, 0, 4, &mut out, &DecimateOption::default()).unwrap();
	assert_eq!(
		out[0],
		PlotColumn {
			min: 1.0,
			max: 1.0,
			avg: 1.0,
			valid: 1
		}
	);
	let option = DecimateOption {
		valid_range: false,
		..Default::default()
	};
	decimate(&data, &ch, 0, 4, &mut out, &option).unwrap();
	assert_eq!(
		out[0],
		PlotColumn {
			min: 1.0,
			max: 500.0,
			avg: 250.5,
			valid: 2
		}
	);
}

// 不正な引数はエラーになり、出力を変えない
#[test]
fn bad_arguments() {
	let raw = [0u8; 40];
	assert_eq!(DataView::new(&raw, 4, 11, 11).unwrap_err(), DataError::BadLayout);
	assert_eq!(DataView::new(&raw, 0, 10, 10).unwrap_err(), DataError::BadLayout);
	assert_eq!(DataView::new(&raw, 4, 10, 11).unwrap_err(), DataError::BadLayout);
	assert_eq!(DataView::new(&raw, 4, 10, i64::MIN).unwrap_err(), DataError::BadLayout);
	assert_eq!(DataView::new(&raw, 4, -1, 0).unwrap_err(), DataError::BadLayout);
	assert_eq!(DataType::from_code(8), None);

	let data = DataView::new(&raw, 4, 10, 8).unwrap();
	let good = channel(DataType::R32, 0);
	let keep = PlotColumn {
		min: 1.0,
		max: 2.0,
		avg: 3.0,
		valid: 4,
	};
	let mut out = [keep];
	let option = DecimateOption::default();
	for (start, end) in [(-1, 8), (0, 9), (5, 5), (6, 5)] {
		assert_eq!(
			decimate(&data, &good, start, end, &mut out, &option),
			Err(DataError::BadRange)
		);
	}
	assert_eq!(decimate(&data, &good, 0, 8, &mut [], &option), Err(DataError::BadRange));
	let bad = [
		Channel { offset: 1, ..good },
		Channel {
			offset: usize::MAX,
			..good
		},
		Channel { delay: 3, ..good },
		Channel {
			bit: 8,
			..channel(DataType::B8, 0)
		},
	];
	for ch in bad {
		assert_eq!(
			decimate(&data, &ch, 0, 8, &mut out, &option),
			Err(DataError::BadChannel)
		);
		let limit = Limit {
			data,
			channel: ch,
			cond: LimitCond::Less,
			threshold: 0.0,
		};
		let option = DecimateOption {
			limit: Some(&limit),
			..Default::default()
		};
		assert_eq!(
			decimate(&data, &good, 0, 8, &mut out, &option),
			Err(DataError::BadChannel)
		);
	}
	assert_eq!(out, [keep]);
}
