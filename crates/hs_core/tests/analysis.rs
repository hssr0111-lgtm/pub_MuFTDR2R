//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
//	装置		:	MuFTDR2R 時系列データ表示・解析（試験）
//	ファイル名	:	analysis.rs
//	目的		:	2次元頻度、読み取り線の検索、フィルター、FFT、周波数の変換の試験。素朴な計算と比べる
//	作成		:	2026/12/27	渡辺　裕朗
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
use hs_core::autoline::{self, BandState, Condition, CrossState, Lines};
use hs_core::axis::TimeAxis;
use hs_core::data::{Channel, DataError, DataType, DataView};
use hs_core::filter::{self, Limit, Pass, Target, Values};
use hs_core::hist::{self, Axis};
use hs_core::{fft, resample};

// 換算なしのチャンネル
fn channel(data_type: DataType, offset: usize) -> Channel {
	Channel {
		data_type,
		offset,
		bit: 0,
		scale_a: 1.0,
		scale_b: 0.0,
		min_limit: -1000.0,
		max_limit: 1000.0,
		delay: 0,
	}
}

fn bytes(values: &[f32]) -> Vec<u8> {
	values.iter().flat_map(|x| x.to_le_bytes()).collect()
}

fn floats(raw: &[u8]) -> Vec<f32> {
	raw.as_chunks().0.iter().map(|&x| f32::from_le_bytes(x)).collect()
}

// 決まった並びの乱数。0 以上 n 未満
fn random(n: u32) -> impl FnMut() -> u32 {
	let mut x = 2463534242u32;
	move || {
		x ^= x << 13;
		x ^= x >> 17;
		x ^= x << 5;
		x % n
	}
}

// 2次元頻度。範囲の外は端の区分、有効範囲の外は数えない
#[test]
fn hist_counts() {
	let points = [
		(0.0, 0.0),
		(1.5, 0.5),
		(9.0, 1.5),
		(-5.0, 9.0),
		(2000.0, 0.0),
		(f32::NAN, 0.0),
	];
	let raw = bytes(&points.iter().flat_map(|&(x, y)| [x, y]).collect::<Vec<_>>());
	let data = DataView::new(&raw, 8, 6, 6).unwrap();
	let axis = |offset, bins| Axis {
		data,
		rows: None,
		channel: channel(DataType::R32, offset),
		from: 0.0,
		to: f64::from(bins),
		tick: 1.0,
		bins,
	};
	let mut counts = [0; 6];
	hist::add(&axis(0, 3), &axis(4, 2), 0, 6, &mut counts).unwrap();
	assert_eq!(counts, [1, 1, 0, 1, 0, 1]);
	// 分けて数えても同じ
	let mut parts = [0; 6];
	for pos in 0..6 {
		hist::add(&axis(0, 3), &axis(4, 2), pos, 1, &mut parts).unwrap();
	}
	assert_eq!(parts, counts);
	let error = hist::add(&axis(0, 3), &axis(4, 2), 0, 6, &mut [0; 5]);
	assert_eq!(error, Err(DataError::BadRange));
}

// 閾値の検索。受け取り先が小さくて何度も止まっても、結果は同じ
#[test]
fn lines_cross_and_band() {
	let raw = bytes(&[0.0, 0.0, 5.0, 5.0, 5.0, 0.0, 0.0, 5.0, 0.0, 0.0]);
	let data = DataView::new(&raw, 4, 10, 10).unwrap();
	let ch = channel(DataType::R32, 0);
	for room in [1, 2, 10] {
		let run = |keep, old: &[i64]| {
			let (mut state, mut found, mut pos) = (
				CrossState {
					last: -1,
					up: 1,
					enable: 1,
					..Default::default()
				},
				vec![],
				0,
			);
			while pos < 10 {
				let mut out = vec![0; room];
				let mut lines = Lines::new(old, &mut out);
				pos = autoline::cross(
					&data,
					&ch,
					(pos, 10),
					true,
					Condition::Cross,
					2.0,
					keep,
					&mut state,
					&mut lines,
				)
				.unwrap();
				let n = lines.len();
				found.extend_from_slice(&out[..n]);
			}
			found
		};
		// 線を加えた後は、手前側に戻るまで加えない。1点だけの山の 7 では、下りの線は付かない
		assert_eq!(run(1, &[]), [2, 5, 7]);
		assert_eq!(run(1, &[5]), [2, 7]);
		assert_eq!(run(2, &[]), [2, 5]);

		let (mut state, mut found, mut pos) = (
			BandState {
				last: -1,
				..Default::default()
			},
			vec![],
			0,
		);
		while pos < 10 {
			let mut out = vec![0; room];
			let mut lines = Lines::new(&[], &mut out);
			pos = autoline::band(
				&data,
				&ch,
				(pos, 10),
				true,
				Condition::Cross,
				4.0,
				6.0,
				&mut state,
				&mut lines,
			)
			.unwrap();
			let n = lines.len();
			found.extend_from_slice(&out[..n]);
		}
		// 7 は、入った点と出る直前の点が同じ
		assert_eq!(found, [2, 4, 7]);
	}
}

// 移動平均と中央値。毎回並べ直す素朴な計算と比べる
#[test]
fn smoothing_matches_naive() {
	let mut next = random(40);
	for window in [1, 2, 3, 8, 9, 63, 64, 65, 150] {
		let src: Vec<f32> = (0..400 + window)
			.map(|i| match next() {
				0..4 => f32::MAX,
				_ if (100..280).contains(&i) && window < 100 => f32::MAX,
				x => x as f32 - 20.0,
			})
			.collect();
		let (mut mean, mut median, mut lowest) = (vec![0.0; 401], vec![0.0; 401], 0.0);
		filter::moving_average(&src, window, &mut mean).unwrap();
		// 続きの計算に分ける
		filter::moving_median(&src, window, &mut lowest, &mut median[..150]).unwrap();
		filter::moving_median(&src[150..], window, &mut lowest, &mut median[150..]).unwrap();
		// まとまりごとに独立に計算しても同じ
		for block in [1, 7, 64] {
			let mut starts = vec![0.0; 401usize.div_ceil(block)];
			filter::block_lowest(&src, window, block, &mut starts).unwrap();
			for ((i, part), low) in median.chunks(block).enumerate().zip(&mut starts) {
				let mut out = vec![0.0; part.len()];
				filter::moving_median(&src[i * block..], window, low, &mut out).unwrap();
				assert_eq!(out, part, "window {window} block {block} {i}");
			}
		}
		let mut before = 0.0;
		for (i, w) in src.windows(window).enumerate() {
			let mut valid: Vec<f32> = w.iter().copied().filter(|&x| x != f32::MAX).collect();
			valid.sort_by(f32::total_cmp);
			let total: f64 = valid.iter().map(|&x| f64::from(x)).sum();
			if let Some(&first) = valid.first() {
				before = first;
				assert_eq!(mean[i], (total / valid.len() as f64) as f32);
			} else {
				assert!(mean[i].is_nan());
			}
			assert_eq!(median[i], valid.get(valid.len() / 2).copied().unwrap_or(before));
		}
	}
	assert!(filter::block_lowest(&[0.0; 6], 3, 2, &mut [0.0; 3]).is_err());
	assert!(filter::block_lowest(&[0.0; 7], 3, 2, &mut [0.0; 3]).is_ok());
	assert!(filter::moving_average(&[0.0; 4], 3, &mut [0.0; 3]).is_err());
	assert!(filter::moving_median(&[0.0; 4], 0, &mut 0.0, &mut [0.0; 3]).is_err());
}

// 作業配列は、データの外を無効な値にする
#[test]
fn window_outside_is_invalid() {
	let raw = bytes(&[1.0, 5000.0, 3.0]);
	let data = DataView::new(&raw, 4, 3, 3).unwrap();
	let mut out = [0.0; 7];
	filter::read_window(&data, &channel(DataType::R32, 0), -2, &mut out).unwrap();
	assert_eq!(out, [f32::MAX, f32::MAX, 1.0, f32::MAX, 3.0, f32::MAX, f32::MAX]);
}

// 無効な区間の補間。旧版と同じく、直後の1点は 0 のまま
#[test]
fn gaps_are_interpolated() {
	let limit = Limit::new(-10.0, 10.0);
	let mut out = [0.0; 7];
	let next = filter::fill_gaps(&[0.0, 1.0, 2.0, 99.0, 99.0, 8.0, 7.0, 6.0], &limit, 0, &mut out).unwrap();
	assert!(next >= 7);
	assert_eq!(out, [1.0, 2.0, 2.0, 4.0, 0.0, 7.0, 6.0]);
	assert!(filter::fill_gaps(&[0.0; 7], &limit, 0, &mut out).is_err());
}

// 微分と積分。範囲外の点の扱い
#[test]
fn calculus() {
	let limit = Limit::new(-10.0, 10.0);
	let mut out = [0.0; 3];
	filter::differentiate(&[1.0, 3.0, 50.0, 4.0], &limit, 2.0, &mut out);
	assert_eq!(out, [4.0, -10.0, -10.0]);
	let mut sum = 1.0;
	filter::integrate(&[2.0, 50.0, 4.0], &limit, 2.0, &mut sum, &mut out);
	assert_eq!((out, sum), ([2.0, 2.0, 4.0], 4.0));
}

// 結果の書き込み。範囲外の点は元の値を、遅れ補正をした位置に書く
#[test]
fn write_back_keeps_invalid() {
	let mut raw = bytes(&[1.0, 0.0, 99.0, 0.0, 3.0, 0.0]);
	let mut dest = channel(DataType::R32, 4);
	dest.delay = 1;
	let target = Target {
		step_size: 8,
		abs_steps: 3,
		steps: 2,
		first: 0,
		other: None,
		source: channel(DataType::R32, 0),
		dest,
		same: false,
	};
	let values = Values {
		values: &[7.0, 8.0, 9.0],
		first: 0,
		rows: None,
	};
	let limit = Limit::new(-10.0, 10.0);
	filter::write_back(&mut raw, &target, &limit, (0, 3), &values).unwrap();
	assert_eq!(floats(&raw), [1.0, 7.0, 99.0, 0.0, 3.0, 9.0]);
	// 範囲の外、結果が足りない、遅れがあるのに一部の行だけ
	assert!(filter::write_back(&mut raw, &target, &limit, (1, 4), &values).is_err());
	assert!(filter::write_back(&mut raw, &target, &limit, (0, 3), &Values { first: 1, ..values }).is_err());
	assert!(filter::write_back(&mut raw[..16], &target, &limit, (0, 2), &values).is_err());

	// 遅れがなければ、書く範囲の行だけを渡せる。元のチャンネルが別の表にあり、結果が2ステップごとの行のとき
	let other = bytes(&[1.0, 2.0, 99.0]);
	let mut part = bytes(&[0.0; 4]);
	let target = Target {
		steps: 3,
		first: 1,
		other: Some(DataView::new(&other, 4, 3, 3).unwrap()),
		dest: channel(DataType::R32, 4),
		..target
	};
	let values = Values {
		rows: Some(TimeAxis::new(2.0, 1.0, 0.0, 2).unwrap()),
		..values
	};
	filter::write_back(&mut part, &target, &limit, (1, 3), &values).unwrap();
	assert_eq!(floats(&part), [0.0, 7.0, 0.0, 99.0]);
}

// FFT の表。C++版の FftMakewt と FftMakect と同じ作り方
fn tables(n: usize) -> (Vec<f32>, Vec<f32>) {
	let size = n / 4;
	let (mut w, mut c) = (vec![0.0f32; size], vec![0.0f32; size]);
	if size > 1 {
		let half = size / 2;
		let delta = std::f64::consts::FRAC_PI_4 / half as f64;
		c[0] = (delta * half as f64).cos() as f32;
		c[half] = 0.5 * c[0];
		for j in 1..half {
			c[j] = (0.5 * (delta * j as f64).cos()) as f32;
			c[size - j] = (0.5 * (delta * j as f64).sin()) as f32;
		}
	}
	if size > 2 {
		let mut half = size / 2;
		let delta = std::f64::consts::FRAC_PI_4 / half as f64;
		let quarter = std::f64::consts::FRAC_PI_4.cos() as f32;
		(w[0], w[1]) = (1.0, quarter);
		if half >= 4 {
			w[2] = (0.5 / (delta * 2.0).cos()) as f32;
			w[3] = (0.5 / (delta * 6.0).cos()) as f32;
		}
		for j in (4..half).step_by(4) {
			let x = delta * j as f64;
			let (s1, c1) = x.sin_cos();
			let (s3, c3) = (3.0 * x).sin_cos();
			w[j..j + 4].copy_from_slice(&[c1 as f32, s1 as f32, c3 as f32, s3 as f32]);
		}
		let mut from = 0;
		while half > 2 {
			let to = from + half;
			half /= 2;
			(w[to], w[to + 1]) = (1.0, quarter);
			if half >= 4 {
				(w[to + 2], w[to + 3]) = (0.5 / w[from + 4], 0.5 / w[from + 6]);
			}
			for j in (4..half).step_by(4) {
				w.copy_within(from + 2 * j..from + 2 * j + 4, to + j);
			}
			from = to;
		}
	}
	(w, c)
}

// FFT。定義どおりの和と比べ、逆変換で元に戻ることも確かめる
#[test]
fn fft_matches_definition() {
	for n in [2usize, 4, 8, 16, 32, 64, 128, 256, 512, 1024, 2048, 4096] {
		let mut next = random(2001);
		let src: Vec<f32> = (0..n).map(|_| next() as f32 / 1000.0 - 1.0).collect();
		let (w, c) = tables(n);
		let mut a = src.clone();
		fft::transform(&mut a, false, &w, &c).unwrap();
		let error = 1.0e-6 * n as f64;
		for k in (0..=n / 2).step_by(n / 32 + 1).chain([n / 2]) {
			let (mut re, mut im) = (0.0, 0.0);
			for (i, &x) in src.iter().enumerate() {
				let (sin, cos) = (std::f64::consts::TAU * (i * k % n) as f64 / n as f64).sin_cos();
				re += f64::from(x) * cos;
				im += f64::from(x) * sin;
			}
			if k == n / 2 {
				assert!((f64::from(a[1]) - re).abs() < error, "n {n} k {k}");
			} else {
				assert!((f64::from(a[2 * k]) - re).abs() < error, "n {n} k {k}");
				assert!(k == 0 || (f64::from(a[2 * k + 1]) - im).abs() < error, "n {n} k {k}");
			}
		}
		fft::transform(&mut a, true, &w, &c).unwrap();
		assert!(a.iter().zip(&src).all(|(x, y)| (x - y).abs() < 1.0e-5), "n {n}");
	}
	assert!(fft::transform(&mut [0.0; 12], false, &[0.0; 3], &[0.0; 3]).is_err());
	assert!(fft::transform(&mut [0.0; 16], false, &[0.0; 3], &[0.0; 4]).is_err());
}

// 通さない区画だけが 0 になる
#[test]
fn cut_bins() {
	let run = |pass| {
		let mut a = [1.0; 8];
		filter::cut(&mut a, 8.0, pass);
		a
	};
	assert_eq!(run(Pass::Low(2.0)), [1.0, 0.0, 1.0, 1.0, 0.0, 0.0, 0.0, 0.0]);
	assert_eq!(run(Pass::High(2.0)), [0.0, 1.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0]);
	assert_eq!(run(Pass::Band(3.0, 1.0)), run(Pass::Band(1.0, 3.0)));
	assert_eq!(run(Pass::Band(1.0, 3.0)), [0.0, 0.0, 1.0, 1.0, 1.0, 1.0, 0.0, 0.0]);
	assert_eq!(run(Pass::Low(100.0)), [1.0; 8]);
}

// 周波数の変換。途中の値は前後の直線、重なる位置は元の行のまま
#[test]
fn resample_is_linear() {
	let mut raw = vec![];
	for i in 0..100i16 {
		raw.extend((i * 10).to_le_bytes());
		raw.extend(f32::from(i).to_le_bytes());
	}
	let data = DataView::new(&raw, 6, 100, 100).unwrap();
	let channels = [channel(DataType::S16, 0), channel(DataType::R32, 2)];
	let mut out = vec![0; 200 * 6];
	resample::resample(&data, &channels, 0.5, 0, &mut out).unwrap();
	for (i, row) in out.chunks(6).enumerate() {
		// 最後の行より後ろは、最後の値のまま
		let x = (i as f32 / 2.0).min(99.0);
		assert_eq!(i16::from_le_bytes([row[0], row[1]]), (x * 10.0) as i16);
		assert_eq!(f32::from_le_bytes([row[2], row[3], row[4], row[5]]), x);
	}
	// 分けて作っても同じ
	let mut part = vec![0; 70 * 6];
	resample::resample(&data, &channels, 0.5, 90, &mut part).unwrap();
	assert_eq!(part, out[90 * 6..160 * 6]);
	assert!(resample::resample(&data, &channels, 0.0, 0, &mut part).is_err());
	assert!(resample::resample(&data, &channels, 1.0, 0, &mut part[..5]).is_err());
}
