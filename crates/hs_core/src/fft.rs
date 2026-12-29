//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
//	装置		:	MuFTDR2R 時系列データ表示・解析（データ・計算）
//	ファイル名	:	fft.rs
//	目的		:	実数FFT(単精度)。計算の順序と丸めは C++版の HsFftSg と同じ
//	アルゴリズム:	大浦 拓哉氏の fftsg (Split-Radix)。C++版の HsFftSg.cpp から変換した
//	作成		:	2026/12/27	渡辺　裕朗
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
use crate::data::DataError;

// この要素数を超える間は、再帰で分割する
const RECURSIVE_N: usize = 512;

// 旧版(x87)と同じく、float の値は double で計算し、代入で丸める
#[inline(always)]
fn r(x: f64) -> f64 {
	f64::from(x as f32)
}

// i からの N 個を、長さの決まった配列にする。添字の検査は、ここでまとめて済む
#[inline(always)]
fn at<const N: usize>(a: &[f32], i: usize) -> &[f32; N] {
	a[i..]
		.first_chunk()
		.expect("FFT の点数と表の大きさは transform で調べてある")
}
#[inline(always)]
fn at_mut<const N: usize>(a: &mut [f32], i: usize) -> &mut [f32; N] {
	a[i..].first_chunk_mut().expect("FFT の点数は transform で調べてある")
}

type Pairs<'a> = &'a mut [[f32; 2]];

// 先頭から m 個ずつの4つに分けて、実部と虚部の組の並びにする。長さが同じなので、添字の検査は1つで済む
#[inline(always)]
fn quarter_pairs(a: &mut [f32], m: usize) -> (Pairs<'_>, Pairs<'_>, Pairs<'_>, Pairs<'_>) {
	let (a0, rest) = a.split_at_mut(m);
	let (a1, rest) = rest.split_at_mut(m);
	let (a2, rest) = rest.split_at_mut(m);
	let pairs = |x| <[f32]>::as_chunks_mut::<2>(x).0;
	(pairs(a0), pairs(a1), pairs(a2), pairs(&mut rest[..m]))
}

// 配列の値を double で読む
#[inline(always)]
fn g(a: &[f32], i: usize) -> f64 {
	f64::from(a[i])
}

//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
// [関数]	bit_reverse
// [機能]	データをビット反転の順に並べ替える
// [引数]	a	: データ(実部と虚部の交互)。点数は 8 以上の 2 の累乗。結果で上書きする
// [戻値]	なし
// [備考]	なし
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
fn bit_reverse(a: &mut [f32]) {
	// 実部と虚部の組で入れ替える
	let (a, _) = a.as_chunks_mut::<2>();
	// ビット反転の添字の表の作成===================================================================
	let points = a.len();
	// 短い表は、確保の時間を省くためスタックに置く
	let size = 1 << (points.ilog2() / 2);
	let (mut short, mut long) = ([0; 32], Vec::new());
	let table = if size <= short.len() {
		&mut short[..]
	} else {
		long.resize(size, 0);
		&mut long[..]
	};
	let mut m = 1;
	let mut rest = points;
	while m * 4 < rest {
		rest /= 2;
		for i in 0..m {
			table[m + i] = table[i] + rest;
		}
		m *= 2;
	}
	let table = &table[..m];
	// 並べ替え=====================================================================================
	// 入れ替えは互いに独立なので、キャッシュに残る間に済むように、k を BLOCK 個ずつまとめる
	const BLOCK: usize = 8;
	let square = m * 4 == rest;
	for top in (0..m).step_by(BLOCK) {
		let end = m.min(top + BLOCK);
		for (j, &tj) in table[..end].iter().enumerate() {
			let from = top.max(j + 1);
			for (k, &tk) in table[..end].iter().enumerate().skip(from) {
				let (j1, k1) = (j + tk, k + tj);
				a.swap(j1, k1);
				if square {
					a.swap(j1 + m, k1 + 2 * m);
					a.swap(j1 + 2 * m, k1 + m);
					a.swap(j1 + 3 * m, k1 + 3 * m);
				} else {
					a.swap(j1 + m, k1 + m);
				}
			}
		}
	}
	if square {
		for (k, &tk) in table.iter().enumerate() {
			let j1 = k + m + tk;
			a.swap(j1, j1 + m);
		}
	}
}

//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
// [関数]	forward_last8
// [機能]	順変換の、8要素または4要素の複素FFT
// [引数]	n	: a の要素数(実部と虚部を合わせた数)
//			a	: データ(実部と虚部の交互)。結果で上書きする
// [戻値]	なし
// [備考]	なし
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
fn forward_last8(n: usize, a: &mut [f32]) {
	if n == 8 {
		let x0r = g(a, 0) + g(a, 4);
		let x0i = r(g(a, 1) + g(a, 5));
		let x1r = r(g(a, 0) - g(a, 4));
		let x1i = r(g(a, 1) - g(a, 5));
		let x2r = g(a, 2) + g(a, 6);
		let x2i = r(g(a, 3) + g(a, 7));
		let x3r = r(g(a, 2) - g(a, 6));
		let x3i = r(g(a, 3) - g(a, 7));
		a[0] = (x0r + x2r) as f32;
		a[1] = (x0i + x2i) as f32;
		a[2] = (x0r - x2r) as f32;
		a[3] = (x0i - x2i) as f32;
		a[4] = (x1r - x3i) as f32;
		a[5] = (x1i + x3r) as f32;
		a[6] = (x1r + x3i) as f32;
		a[7] = (x1i - x3r) as f32;
	} else if n == 4 {
		let x0r = g(a, 0) - g(a, 2);
		let x0i = r(g(a, 1) - g(a, 3));
		a[0] = (g(a, 0) + g(a, 2)) as f32;
		a[1] = (g(a, 1) + g(a, 3)) as f32;
		a[2] = x0r as f32;
		a[3] = x0i as f32;
	}
}

//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
// [関数]	inverse_last8
// [機能]	逆変換の、8要素または4要素の複素FFT
// [引数]	n	: a の要素数(実部と虚部を合わせた数)
//			a	: データ(実部と虚部の交互)。結果で上書きする
// [戻値]	なし
// [備考]	なし
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
fn inverse_last8(n: usize, a: &mut [f32]) {
	if n == 8 {
		let x0r = g(a, 0) + g(a, 4);
		let x0i = r(g(a, 1) + g(a, 5));
		let x1r = r(g(a, 0) - g(a, 4));
		let x1i = r(g(a, 1) - g(a, 5));
		let x2r = g(a, 2) + g(a, 6);
		let x2i = r(g(a, 3) + g(a, 7));
		let x3r = r(g(a, 2) - g(a, 6));
		let x3i = r(g(a, 3) - g(a, 7));
		a[0] = (x0r + x2r) as f32;
		a[1] = (x0i + x2i) as f32;
		a[2] = (x0r - x2r) as f32;
		a[3] = (x0i - x2i) as f32;
		a[4] = (x1r + x3i) as f32;
		a[5] = (x1i - x3r) as f32;
		a[6] = (x1r - x3i) as f32;
		a[7] = (x1i + x3r) as f32;
	} else if n == 4 {
		let x0r = g(a, 0) - g(a, 2);
		let x0i = r(g(a, 1) - g(a, 3));
		a[0] = (g(a, 0) + g(a, 2)) as f32;
		a[1] = (g(a, 1) + g(a, 3)) as f32;
		a[2] = x0r as f32;
		a[3] = x0i as f32;
	}
}

//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
// [関数]	forward_first
// [機能]	順変換の最初の段のバタフライ
// [引数]	n	: a の要素数(実部と虚部を合わせた数)
//			a	: データ(実部と虚部の交互)。結果で上書きする
//			w	: 回転因子の表
// [戻値]	なし
// [備考]	なし
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
fn forward_first(n: usize, a: &mut [f32], w: &[f32]) {
	// 先頭の点のバタフライ=====================================================================
	let mh = n >> 3;
	let m = 2 * mh;
	let j1 = m;
	let j2 = j1 + m;
	let j3 = j2 + m;
	let x0r = g(a, 0) + g(a, j2);
	let x0i = g(a, 1) + g(a, j2 + 1);
	let x1r = r(g(a, 0) - g(a, j2));
	let x1i = r(g(a, 1) - g(a, j2 + 1));
	let x2r = r(g(a, j1) + g(a, j3));
	let x2i = r(g(a, j1 + 1) + g(a, j3 + 1));
	let x3r = r(g(a, j1) - g(a, j3));
	let x3i = r(g(a, j1 + 1) - g(a, j3 + 1));
	a[0] = x0r as f32;
	a[1] = x0i as f32;
	a[j1] = x2r as f32;
	a[j1 + 1] = x2i as f32;
	a[j2] = (x1r - x3i) as f32;
	a[j2 + 1] = (x1i + x3r) as f32;
	a[j3] = (x1r + x3i) as f32;
	a[j3 + 1] = (x1i - x3r) as f32;
	// 回転因子の初期値-------------------------------------------------------------------------
	let wn4r = g(w, 1);
	let csc1 = g(w, 2);
	let csc3 = g(w, 3);
	let mut wd1r = 1.0;
	let mut wd1i = 0.0;
	let mut wd3r = 1.0;
	let mut wd3i = 0.0;
	let mut k = 0;
	// 4要素ずつ、前側のバタフライ==============================================================
	let (a0, rest) = a[..n].split_at_mut(m);
	let (a1, rest) = rest.split_at_mut(m);
	let (a2, a3) = rest.split_at_mut(m);
	for j in (2..mh - 2).step_by(4) {
		k += 4;
		let v = at::<4>(w, k);
		let wk1r = r(csc1 * (wd1r + g(v, 0)));
		let wk1i = r(csc1 * (wd1i + g(v, 1)));
		let wk3r = r(csc3 * (wd3r + g(v, 2)));
		let wk3i = r(csc3 * (wd3i + g(v, 3)));
		wd1r = g(v, 0);
		wd1i = g(v, 1);
		wd3r = g(v, 2);
		wd3i = g(v, 3);
		let p0 = at_mut::<4>(a0, j);
		let p1 = at_mut::<4>(a1, j);
		let p2 = at_mut::<4>(a2, j);
		let p3 = at_mut::<4>(a3, j);
		let x0r = g(p0, 0) + g(p2, 0);
		let x0i = g(p0, 1) + g(p2, 1);
		let x1r = r(g(p0, 0) - g(p2, 0));
		let x1i = r(g(p0, 1) - g(p2, 1));
		let y0r = r(g(p0, 2) + g(p2, 2));
		let y0i = r(g(p0, 3) + g(p2, 3));
		let y1r = r(g(p0, 2) - g(p2, 2));
		let y1i = r(g(p0, 3) - g(p2, 3));
		let x2r = r(g(p1, 0) + g(p3, 0));
		let x2i = r(g(p1, 1) + g(p3, 1));
		let x3r = r(g(p1, 0) - g(p3, 0));
		let x3i = r(g(p1, 1) - g(p3, 1));
		let y2r = r(g(p1, 2) + g(p3, 2));
		let y2i = r(g(p1, 3) + g(p3, 3));
		let y3r = r(g(p1, 2) - g(p3, 2));
		let y3i = r(g(p1, 3) - g(p3, 3));
		p0[0] = x0r as f32;
		p0[1] = x0i as f32;
		p0[2] = y0r as f32;
		p0[3] = y0i as f32;
		p1[0] = x2r as f32;
		p1[1] = x2i as f32;
		p1[2] = y2r as f32;
		p1[3] = y2i as f32;
		// 差の組に回転因子を掛ける
		let x0r = x1r - x3i;
		let x0i = x1i + x3r;
		p2[0] = (wk1r * x0r - wk1i * x0i) as f32;
		p2[1] = (wk1r * x0i + wk1i * x0r) as f32;
		let x0r = y1r - y3i;
		let x0i = y1i + y3r;
		p2[2] = (wd1r * x0r - wd1i * x0i) as f32;
		p2[3] = (wd1r * x0i + wd1i * x0r) as f32;
		let x0r = x1r + x3i;
		let x0i = x1i - x3r;
		p3[0] = (wk3r * x0r - wk3i * x0i) as f32;
		p3[1] = (wk3r * x0i + wk3i * x0r) as f32;
		let x0r = y1r + y3i;
		let x0i = y1i - y3r;
		p3[2] = (wd3r * x0r - wd3i * x0i) as f32;
		p3[3] = (wd3r * x0i + wd3i * x0r) as f32;
		// 折り返した後ろ側のバタフライ---------------------------------------------------------
		let back = m - j - 2;
		let p0 = at_mut::<4>(a0, back);
		let p1 = at_mut::<4>(a1, back);
		let p2 = at_mut::<4>(a2, back);
		let p3 = at_mut::<4>(a3, back);
		let x0r = g(p0, 2) + g(p2, 2);
		let x0i = g(p0, 3) + g(p2, 3);
		let x1r = r(g(p0, 2) - g(p2, 2));
		let x1i = r(g(p0, 3) - g(p2, 3));
		let y0r = r(g(p0, 0) + g(p2, 0));
		let y0i = r(g(p0, 1) + g(p2, 1));
		let y1r = r(g(p0, 0) - g(p2, 0));
		let y1i = r(g(p0, 1) - g(p2, 1));
		let x2r = r(g(p1, 2) + g(p3, 2));
		let x2i = r(g(p1, 3) + g(p3, 3));
		let x3r = r(g(p1, 2) - g(p3, 2));
		let x3i = r(g(p1, 3) - g(p3, 3));
		let y2r = r(g(p1, 0) + g(p3, 0));
		let y2i = r(g(p1, 1) + g(p3, 1));
		let y3r = r(g(p1, 0) - g(p3, 0));
		let y3i = r(g(p1, 1) - g(p3, 1));
		p0[2] = x0r as f32;
		p0[3] = x0i as f32;
		p0[0] = y0r as f32;
		p0[1] = y0i as f32;
		p1[2] = x2r as f32;
		p1[3] = x2i as f32;
		p1[0] = y2r as f32;
		p1[1] = y2i as f32;
		let x0r = x1r - x3i;
		let x0i = x1i + x3r;
		p2[2] = (wk1i * x0r - wk1r * x0i) as f32;
		p2[3] = (wk1i * x0i + wk1r * x0r) as f32;
		let x0r = y1r - y3i;
		let x0i = y1i + y3r;
		p2[0] = (wd1i * x0r - wd1r * x0i) as f32;
		p2[1] = (wd1i * x0i + wd1r * x0r) as f32;
		let x0r = x1r + x3i;
		let x0i = x1i - x3r;
		p3[2] = (-wk3i * x0r + wk3r * x0i) as f32;
		p3[3] = (-wk3i * x0i - wk3r * x0r) as f32;
		let x0r = y1r + y3i;
		let x0i = y1i - y3r;
		p3[0] = (-wd3i * x0r + wd3r * x0i) as f32;
		p3[1] = (-wd3i * x0i - wd3r * x0r) as f32;
	}
	// 中央の手前の点---------------------------------------------------------------------------
	let wk1r = csc1 * (wd1r + wn4r);
	let wk1i = csc1 * (wd1i + wn4r);
	let wk3r = r(csc3 * (wd3r - wn4r));
	let wk3i = r(csc3 * (wd3i + wn4r));
	let j0 = mh;
	let j1 = j0 + m;
	let j2 = j1 + m;
	let j3 = j2 + m;
	let x0r = g(a, j0 - 2) + g(a, j2 - 2);
	let x0i = g(a, j0 - 1) + g(a, j2 - 1);
	let x1r = r(g(a, j0 - 2) - g(a, j2 - 2));
	let x1i = r(g(a, j0 - 1) - g(a, j2 - 1));
	let x2r = r(g(a, j1 - 2) + g(a, j3 - 2));
	let x2i = r(g(a, j1 - 1) + g(a, j3 - 1));
	let x3r = r(g(a, j1 - 2) - g(a, j3 - 2));
	let x3i = r(g(a, j1 - 1) - g(a, j3 - 1));
	a[j0 - 2] = x0r as f32;
	a[j0 - 1] = x0i as f32;
	a[j1 - 2] = x2r as f32;
	a[j1 - 1] = x2i as f32;
	// 差の組に回転因子を掛ける
	let x0r = x1r - x3i;
	let x0i = x1i + x3r;
	a[j2 - 2] = (wk1r * x0r - wk1i * x0i) as f32;
	a[j2 - 1] = (wk1r * x0i + wk1i * x0r) as f32;
	let x0r = x1r + x3i;
	let x0i = x1i - x3r;
	a[j3 - 2] = (wk3r * x0r - wk3i * x0i) as f32;
	a[j3 - 1] = (wk3r * x0i + wk3i * x0r) as f32;
	// 中央の点---------------------------------------------------------------------------------
	let x0r = g(a, j0) + g(a, j2);
	let x0i = g(a, j0 + 1) + g(a, j2 + 1);
	let x1r = r(g(a, j0) - g(a, j2));
	let x1i = r(g(a, j0 + 1) - g(a, j2 + 1));
	let x2r = r(g(a, j1) + g(a, j3));
	let x2i = r(g(a, j1 + 1) + g(a, j3 + 1));
	let x3r = r(g(a, j1) - g(a, j3));
	let x3i = r(g(a, j1 + 1) - g(a, j3 + 1));
	a[j0] = x0r as f32;
	a[j0 + 1] = x0i as f32;
	a[j1] = x2r as f32;
	a[j1 + 1] = x2i as f32;
	let x0r = x1r - x3i;
	let x0i = x1i + x3r;
	a[j2] = (wn4r * (x0r - x0i)) as f32;
	a[j2 + 1] = (wn4r * (x0i + x0r)) as f32;
	let x0r = x1r + x3i;
	let x0i = x1i - x3r;
	a[j3] = (-wn4r * (x0r + x0i)) as f32;
	a[j3 + 1] = (-wn4r * (x0i - x0r)) as f32;
	// 中央の次の点-----------------------------------------------------------------------------
	let x0r = g(a, j0 + 2) + g(a, j2 + 2);
	let x0i = g(a, j0 + 3) + g(a, j2 + 3);
	let x1r = r(g(a, j0 + 2) - g(a, j2 + 2));
	let x1i = r(g(a, j0 + 3) - g(a, j2 + 3));
	let x2r = r(g(a, j1 + 2) + g(a, j3 + 2));
	let x2i = r(g(a, j1 + 3) + g(a, j3 + 3));
	let x3r = r(g(a, j1 + 2) - g(a, j3 + 2));
	let x3i = r(g(a, j1 + 3) - g(a, j3 + 3));
	a[j0 + 2] = x0r as f32;
	a[j0 + 3] = x0i as f32;
	a[j1 + 2] = x2r as f32;
	a[j1 + 3] = x2i as f32;
	let x0r = x1r - x3i;
	let x0i = x1i + x3r;
	a[j2 + 2] = (wk1i * x0r - wk1r * x0i) as f32;
	a[j2 + 3] = (wk1i * x0i + wk1r * x0r) as f32;
	let x0r = x1r + x3i;
	let x0i = x1i - x3r;
	a[j3 + 2] = (-wk3i * x0r + wk3r * x0i) as f32;
	a[j3 + 3] = (-wk3i * x0i - wk3r * x0r) as f32;
}

//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
// [関数]	inverse_first
// [機能]	逆変換の最初の段のバタフライ
// [引数]	n	: a の要素数(実部と虚部を合わせた数)
//			a	: データ(実部と虚部の交互)。結果で上書きする
//			w	: 回転因子の表
// [戻値]	なし
// [備考]	なし
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
fn inverse_first(n: usize, a: &mut [f32], w: &[f32]) {
	// 先頭の点のバタフライ=====================================================================
	let mh = n >> 3;
	let m = 2 * mh;
	let j1 = m;
	let j2 = j1 + m;
	let j3 = j2 + m;
	let x0r = g(a, 0) + g(a, j2);
	let x0i = g(a, 1) + g(a, j2 + 1);
	let x1r = r(g(a, 0) - g(a, j2));
	let x1i = r(g(a, 1) - g(a, j2 + 1));
	let x2r = r(g(a, j1) + g(a, j3));
	let x2i = r(g(a, j1 + 1) + g(a, j3 + 1));
	let x3r = r(g(a, j1) - g(a, j3));
	let x3i = r(g(a, j1 + 1) - g(a, j3 + 1));
	a[0] = x0r as f32;
	a[1] = x0i as f32;
	a[j1] = x2r as f32;
	a[j1 + 1] = x2i as f32;
	a[j2] = (x1r + x3i) as f32;
	a[j2 + 1] = (x1i - x3r) as f32;
	a[j3] = (x1r - x3i) as f32;
	a[j3 + 1] = (x1i + x3r) as f32;
	// 回転因子の初期値-------------------------------------------------------------------------
	let wn4r = g(w, 1);
	let csc1 = g(w, 2);
	let csc3 = g(w, 3);
	let mut wd1r = 1.0;
	let mut wd1i = 0.0;
	let mut wd3r = 1.0;
	let mut wd3i = 0.0;
	let mut k = 0;
	// 4要素ずつ、前側のバタフライ==============================================================
	let (a0, rest) = a[..n].split_at_mut(m);
	let (a1, rest) = rest.split_at_mut(m);
	let (a2, a3) = rest.split_at_mut(m);
	for j in (2..mh - 2).step_by(4) {
		k += 4;
		let v = at::<4>(w, k);
		let wk1r = r(csc1 * (wd1r + g(v, 0)));
		let wk1i = r(csc1 * (wd1i + g(v, 1)));
		let wk3r = r(csc3 * (wd3r + g(v, 2)));
		let wk3i = r(csc3 * (wd3i + g(v, 3)));
		wd1r = g(v, 0);
		wd1i = g(v, 1);
		wd3r = g(v, 2);
		wd3i = g(v, 3);
		let p0 = at_mut::<4>(a0, j);
		let p1 = at_mut::<4>(a1, j);
		let p2 = at_mut::<4>(a2, j);
		let p3 = at_mut::<4>(a3, j);
		let x0r = g(p0, 0) + g(p2, 0);
		let x0i = g(p0, 1) + g(p2, 1);
		let x1r = r(g(p0, 0) - g(p2, 0));
		let x1i = r(g(p0, 1) - g(p2, 1));
		let y0r = r(g(p0, 2) + g(p2, 2));
		let y0i = r(g(p0, 3) + g(p2, 3));
		let y1r = r(g(p0, 2) - g(p2, 2));
		let y1i = r(g(p0, 3) - g(p2, 3));
		let x2r = r(g(p1, 0) + g(p3, 0));
		let x2i = r(g(p1, 1) + g(p3, 1));
		let x3r = r(g(p1, 0) - g(p3, 0));
		let x3i = r(g(p1, 1) - g(p3, 1));
		let y2r = r(g(p1, 2) + g(p3, 2));
		let y2i = r(g(p1, 3) + g(p3, 3));
		let y3r = r(g(p1, 2) - g(p3, 2));
		let y3i = r(g(p1, 3) - g(p3, 3));
		p0[0] = x0r as f32;
		p0[1] = x0i as f32;
		p0[2] = y0r as f32;
		p0[3] = y0i as f32;
		p1[0] = x2r as f32;
		p1[1] = x2i as f32;
		p1[2] = y2r as f32;
		p1[3] = y2i as f32;
		// 差の組に回転因子を掛ける
		let x0r = x1r + x3i;
		let x0i = x1i - x3r;
		p2[0] = (wk1r * x0r + wk1i * x0i) as f32;
		p2[1] = (wk1r * x0i - wk1i * x0r) as f32;
		let x0r = y1r + y3i;
		let x0i = y1i - y3r;
		p2[2] = (wd1r * x0r + wd1i * x0i) as f32;
		p2[3] = (wd1r * x0i - wd1i * x0r) as f32;
		let x0r = x1r - x3i;
		let x0i = x1i + x3r;
		p3[0] = (wk3r * x0r + wk3i * x0i) as f32;
		p3[1] = (wk3r * x0i - wk3i * x0r) as f32;
		let x0r = y1r - y3i;
		let x0i = y1i + y3r;
		p3[2] = (wd3r * x0r + wd3i * x0i) as f32;
		p3[3] = (wd3r * x0i - wd3i * x0r) as f32;
		// 折り返した後ろ側のバタフライ---------------------------------------------------------
		let back = m - j - 2;
		let p0 = at_mut::<4>(a0, back);
		let p1 = at_mut::<4>(a1, back);
		let p2 = at_mut::<4>(a2, back);
		let p3 = at_mut::<4>(a3, back);
		let x0r = g(p0, 2) + g(p2, 2);
		let x0i = g(p0, 3) + g(p2, 3);
		let x1r = r(g(p0, 2) - g(p2, 2));
		let x1i = r(g(p0, 3) - g(p2, 3));
		let y0r = r(g(p0, 0) + g(p2, 0));
		let y0i = r(g(p0, 1) + g(p2, 1));
		let y1r = r(g(p0, 0) - g(p2, 0));
		let y1i = r(g(p0, 1) - g(p2, 1));
		let x2r = r(g(p1, 2) + g(p3, 2));
		let x2i = r(g(p1, 3) + g(p3, 3));
		let x3r = r(g(p1, 2) - g(p3, 2));
		let x3i = r(g(p1, 3) - g(p3, 3));
		let y2r = r(g(p1, 0) + g(p3, 0));
		let y2i = r(g(p1, 1) + g(p3, 1));
		let y3r = r(g(p1, 0) - g(p3, 0));
		let y3i = r(g(p1, 1) - g(p3, 1));
		p0[2] = x0r as f32;
		p0[3] = x0i as f32;
		p0[0] = y0r as f32;
		p0[1] = y0i as f32;
		p1[2] = x2r as f32;
		p1[3] = x2i as f32;
		p1[0] = y2r as f32;
		p1[1] = y2i as f32;
		let x0r = x1r + x3i;
		let x0i = x1i - x3r;
		p2[2] = (wk1i * x0r + wk1r * x0i) as f32;
		p2[3] = (wk1i * x0i - wk1r * x0r) as f32;
		let x0r = y1r + y3i;
		let x0i = y1i - y3r;
		p2[0] = (wd1i * x0r + wd1r * x0i) as f32;
		p2[1] = (wd1i * x0i - wd1r * x0r) as f32;
		let x0r = x1r - x3i;
		let x0i = x1i + x3r;
		p3[2] = (-wk3i * x0r - wk3r * x0i) as f32;
		p3[3] = (-wk3i * x0i + wk3r * x0r) as f32;
		let x0r = y1r - y3i;
		let x0i = y1i + y3r;
		p3[0] = (-wd3i * x0r - wd3r * x0i) as f32;
		p3[1] = (-wd3i * x0i + wd3r * x0r) as f32;
	}
	// 中央の手前の点---------------------------------------------------------------------------
	let wk1r = csc1 * (wd1r + wn4r);
	let wk1i = csc1 * (wd1i + wn4r);
	let wk3r = r(csc3 * (wd3r - wn4r));
	let wk3i = r(csc3 * (wd3i + wn4r));
	let j0 = mh;
	let j1 = j0 + m;
	let j2 = j1 + m;
	let j3 = j2 + m;
	let x0r = g(a, j0 - 2) + g(a, j2 - 2);
	let x0i = g(a, j0 - 1) + g(a, j2 - 1);
	let x1r = r(g(a, j0 - 2) - g(a, j2 - 2));
	let x1i = r(g(a, j0 - 1) - g(a, j2 - 1));
	let x2r = r(g(a, j1 - 2) + g(a, j3 - 2));
	let x2i = r(g(a, j1 - 1) + g(a, j3 - 1));
	let x3r = r(g(a, j1 - 2) - g(a, j3 - 2));
	let x3i = r(g(a, j1 - 1) - g(a, j3 - 1));
	a[j0 - 2] = x0r as f32;
	a[j0 - 1] = x0i as f32;
	a[j1 - 2] = x2r as f32;
	a[j1 - 1] = x2i as f32;
	// 差の組に回転因子を掛ける
	let x0r = x1r + x3i;
	let x0i = x1i - x3r;
	a[j2 - 2] = (wk1r * x0r + wk1i * x0i) as f32;
	a[j2 - 1] = (wk1r * x0i - wk1i * x0r) as f32;
	let x0r = x1r - x3i;
	let x0i = x1i + x3r;
	a[j3 - 2] = (wk3r * x0r + wk3i * x0i) as f32;
	a[j3 - 1] = (wk3r * x0i - wk3i * x0r) as f32;
	// 中央の点---------------------------------------------------------------------------------
	let x0r = g(a, j0) + g(a, j2);
	let x0i = g(a, j0 + 1) + g(a, j2 + 1);
	let x1r = r(g(a, j0) - g(a, j2));
	let x1i = r(g(a, j0 + 1) - g(a, j2 + 1));
	let x2r = r(g(a, j1) + g(a, j3));
	let x2i = r(g(a, j1 + 1) + g(a, j3 + 1));
	let x3r = r(g(a, j1) - g(a, j3));
	let x3i = r(g(a, j1 + 1) - g(a, j3 + 1));
	a[j0] = x0r as f32;
	a[j0 + 1] = x0i as f32;
	a[j1] = x2r as f32;
	a[j1 + 1] = x2i as f32;
	let x0r = x1r + x3i;
	let x0i = x1i - x3r;
	a[j2] = (wn4r * (x0r + x0i)) as f32;
	a[j2 + 1] = (wn4r * (x0i - x0r)) as f32;
	let x0r = x1r - x3i;
	let x0i = x1i + x3r;
	a[j3] = (-wn4r * (x0r - x0i)) as f32;
	a[j3 + 1] = (-wn4r * (x0i + x0r)) as f32;
	// 中央の次の点-----------------------------------------------------------------------------
	let x0r = g(a, j0 + 2) + g(a, j2 + 2);
	let x0i = g(a, j0 + 3) + g(a, j2 + 3);
	let x1r = r(g(a, j0 + 2) - g(a, j2 + 2));
	let x1i = r(g(a, j0 + 3) - g(a, j2 + 3));
	let x2r = r(g(a, j1 + 2) + g(a, j3 + 2));
	let x2i = r(g(a, j1 + 3) + g(a, j3 + 3));
	let x3r = r(g(a, j1 + 2) - g(a, j3 + 2));
	let x3i = r(g(a, j1 + 3) - g(a, j3 + 3));
	a[j0 + 2] = x0r as f32;
	a[j0 + 3] = x0i as f32;
	a[j1 + 2] = x2r as f32;
	a[j1 + 3] = x2i as f32;
	let x0r = x1r + x3i;
	let x0i = x1i - x3r;
	a[j2 + 2] = (wk1i * x0r + wk1r * x0i) as f32;
	a[j2 + 3] = (wk1i * x0i - wk1r * x0r) as f32;
	let x0r = x1r - x3i;
	let x0i = x1i + x3r;
	a[j3 + 2] = (-wk3i * x0r - wk3r * x0i) as f32;
	a[j3 + 3] = (-wk3i * x0i + wk3r * x0r) as f32;
}

//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
// [関数]	forward_middle
// [機能]	順変換の中間の段のバタフライ
// [引数]	n	: a の要素数(実部と虚部を合わせた数)
//			a	: データ(実部と虚部の交互)。結果で上書きする
//			w	: 回転因子の表の、この段で使う位置
// [戻値]	なし
// [備考]	なし
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
fn forward_middle(n: usize, a: &mut [f32], w: &[f32]) {
	// 先頭の点のバタフライ=====================================================================
	let mh = n >> 3;
	let m = 2 * mh;
	let j1 = m;
	let j2 = j1 + m;
	let j3 = j2 + m;
	let x0r = g(a, 0) + g(a, j2);
	let x0i = g(a, 1) + g(a, j2 + 1);
	let x1r = r(g(a, 0) - g(a, j2));
	let x1i = r(g(a, 1) - g(a, j2 + 1));
	let x2r = r(g(a, j1) + g(a, j3));
	let x2i = r(g(a, j1 + 1) + g(a, j3 + 1));
	let x3r = r(g(a, j1) - g(a, j3));
	let x3i = r(g(a, j1 + 1) - g(a, j3 + 1));
	a[0] = x0r as f32;
	a[1] = x0i as f32;
	a[j1] = x2r as f32;
	a[j1 + 1] = x2i as f32;
	a[j2] = (x1r - x3i) as f32;
	a[j2 + 1] = (x1i + x3r) as f32;
	a[j3] = (x1r + x3i) as f32;
	a[j3 + 1] = (x1i - x3r) as f32;
	let wn4r = g(w, 1);
	let (a0, a1, a2, a3) = quarter_pairs(a, m);
	let w4 = w.as_chunks::<4>().0;
	// 2要素ずつ、前側のバタフライ==============================================================
	for i in 1..mh / 2 {
		let v = &w4[i];
		let (wk1r, wk1i) = (g(v, 0), g(v, 1));
		let (wk3r, wk3i) = (g(v, 2), g(v, 3));
		let (p0, p1, p2, p3) = (&mut a0[i], &mut a1[i], &mut a2[i], &mut a3[i]);
		let x0r = g(p0, 0) + g(p2, 0);
		let x0i = g(p0, 1) + g(p2, 1);
		let x1r = r(g(p0, 0) - g(p2, 0));
		let x1i = r(g(p0, 1) - g(p2, 1));
		let x2r = r(g(p1, 0) + g(p3, 0));
		let x2i = r(g(p1, 1) + g(p3, 1));
		let x3r = r(g(p1, 0) - g(p3, 0));
		let x3i = r(g(p1, 1) - g(p3, 1));
		p0[0] = x0r as f32;
		p0[1] = x0i as f32;
		p1[0] = x2r as f32;
		p1[1] = x2i as f32;
		let x0r = x1r - x3i;
		let x0i = x1i + x3r;
		p2[0] = (wk1r * x0r - wk1i * x0i) as f32;
		p2[1] = (wk1r * x0i + wk1i * x0r) as f32;
		// 差の組に回転因子を掛ける
		let x0r = x1r + x3i;
		let x0i = x1i - x3r;
		p3[0] = (wk3r * x0r - wk3i * x0i) as f32;
		p3[1] = (wk3r * x0i + wk3i * x0r) as f32;
		// 折り返した後ろ側のバタフライ=========================================================
		let back = m / 2 - i;
		let (p0, p1, p2, p3) = (&mut a0[back], &mut a1[back], &mut a2[back], &mut a3[back]);
		let x0r = g(p0, 0) + g(p2, 0);
		let x0i = g(p0, 1) + g(p2, 1);
		let x1r = r(g(p0, 0) - g(p2, 0));
		let x1i = r(g(p0, 1) - g(p2, 1));
		let x2r = r(g(p1, 0) + g(p3, 0));
		let x2i = r(g(p1, 1) + g(p3, 1));
		let x3r = r(g(p1, 0) - g(p3, 0));
		let x3i = r(g(p1, 1) - g(p3, 1));
		p0[0] = x0r as f32;
		p0[1] = x0i as f32;
		p1[0] = x2r as f32;
		p1[1] = x2i as f32;
		let x0r = x1r - x3i;
		let x0i = x1i + x3r;
		p2[0] = (wk1i * x0r - wk1r * x0i) as f32;
		p2[1] = (wk1i * x0i + wk1r * x0r) as f32;
		// 差の組に回転因子を掛ける
		let x0r = x1r + x3i;
		let x0i = x1i - x3r;
		p3[0] = (-wk3i * x0r + wk3r * x0i) as f32;
		p3[1] = (-wk3i * x0i - wk3r * x0r) as f32;
	}
	// 中央の点=================================================================================
	let j0 = mh;
	let j1 = j0 + m;
	let j2 = j1 + m;
	let j3 = j2 + m;
	let x0r = g(a, j0) + g(a, j2);
	let x0i = g(a, j0 + 1) + g(a, j2 + 1);
	let x1r = r(g(a, j0) - g(a, j2));
	let x1i = r(g(a, j0 + 1) - g(a, j2 + 1));
	let x2r = r(g(a, j1) + g(a, j3));
	let x2i = r(g(a, j1 + 1) + g(a, j3 + 1));
	let x3r = r(g(a, j1) - g(a, j3));
	let x3i = r(g(a, j1 + 1) - g(a, j3 + 1));
	a[j0] = x0r as f32;
	a[j0 + 1] = x0i as f32;
	a[j1] = x2r as f32;
	a[j1 + 1] = x2i as f32;
	let x0r = x1r - x3i;
	let x0i = x1i + x3r;
	a[j2] = (wn4r * (x0r - x0i)) as f32;
	a[j2 + 1] = (wn4r * (x0i + x0r)) as f32;
	let x0r = x1r + x3i;
	let x0i = x1i - x3r;
	a[j3] = (-wn4r * (x0r + x0i)) as f32;
	a[j3 + 1] = (-wn4r * (x0i - x0r)) as f32;
}

//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
// [関数]	inverse_middle
// [機能]	逆変換の中間の段のバタフライ
// [引数]	n	: a の要素数(実部と虚部を合わせた数)
//			a	: データ(実部と虚部の交互)。結果で上書きする
//			w	: 回転因子の表の、この段で使う位置
// [戻値]	なし
// [備考]	なし
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
fn inverse_middle(n: usize, a: &mut [f32], w: &[f32]) {
	// 先頭の点のバタフライ=====================================================================
	let mh = n >> 3;
	let m = 2 * mh;
	let j1 = m;
	let j2 = j1 + m;
	let j3 = j2 + m;
	let x0r = g(a, 0) + g(a, j2);
	let x0i = g(a, 1) + g(a, j2 + 1);
	let x1r = r(g(a, 0) - g(a, j2));
	let x1i = r(g(a, 1) - g(a, j2 + 1));
	let x2r = r(g(a, j1) + g(a, j3));
	let x2i = r(g(a, j1 + 1) + g(a, j3 + 1));
	let x3r = r(g(a, j1) - g(a, j3));
	let x3i = r(g(a, j1 + 1) - g(a, j3 + 1));
	a[0] = x0r as f32;
	a[1] = x0i as f32;
	a[j1] = x2r as f32;
	a[j1 + 1] = x2i as f32;
	a[j2] = (x1r + x3i) as f32;
	a[j2 + 1] = (x1i - x3r) as f32;
	a[j3] = (x1r - x3i) as f32;
	a[j3 + 1] = (x1i + x3r) as f32;
	let wn4r = g(w, 1);
	let (a0, a1, a2, a3) = quarter_pairs(a, m);
	let w4 = w.as_chunks::<4>().0;
	// 2要素ずつ、前側のバタフライ==============================================================
	for i in 1..mh / 2 {
		let v = &w4[i];
		let (wk1r, wk1i) = (g(v, 0), g(v, 1));
		let (wk3r, wk3i) = (g(v, 2), g(v, 3));
		let (p0, p1, p2, p3) = (&mut a0[i], &mut a1[i], &mut a2[i], &mut a3[i]);
		let x0r = g(p0, 0) + g(p2, 0);
		let x0i = g(p0, 1) + g(p2, 1);
		let x1r = r(g(p0, 0) - g(p2, 0));
		let x1i = r(g(p0, 1) - g(p2, 1));
		let x2r = r(g(p1, 0) + g(p3, 0));
		let x2i = r(g(p1, 1) + g(p3, 1));
		let x3r = r(g(p1, 0) - g(p3, 0));
		let x3i = r(g(p1, 1) - g(p3, 1));
		p0[0] = x0r as f32;
		p0[1] = x0i as f32;
		p1[0] = x2r as f32;
		p1[1] = x2i as f32;
		let x0r = x1r + x3i;
		let x0i = x1i - x3r;
		p2[0] = (wk1r * x0r + wk1i * x0i) as f32;
		p2[1] = (wk1r * x0i - wk1i * x0r) as f32;
		// 差の組に回転因子を掛ける
		let x0r = x1r - x3i;
		let x0i = x1i + x3r;
		p3[0] = (wk3r * x0r + wk3i * x0i) as f32;
		p3[1] = (wk3r * x0i - wk3i * x0r) as f32;
		// 折り返した後ろ側のバタフライ=========================================================
		let back = m / 2 - i;
		let (p0, p1, p2, p3) = (&mut a0[back], &mut a1[back], &mut a2[back], &mut a3[back]);
		let x0r = g(p0, 0) + g(p2, 0);
		let x0i = g(p0, 1) + g(p2, 1);
		let x1r = r(g(p0, 0) - g(p2, 0));
		let x1i = r(g(p0, 1) - g(p2, 1));
		let x2r = r(g(p1, 0) + g(p3, 0));
		let x2i = r(g(p1, 1) + g(p3, 1));
		let x3r = r(g(p1, 0) - g(p3, 0));
		let x3i = r(g(p1, 1) - g(p3, 1));
		p0[0] = x0r as f32;
		p0[1] = x0i as f32;
		p1[0] = x2r as f32;
		p1[1] = x2i as f32;
		let x0r = x1r + x3i;
		let x0i = x1i - x3r;
		p2[0] = (wk1i * x0r + wk1r * x0i) as f32;
		p2[1] = (wk1i * x0i - wk1r * x0r) as f32;
		// 差の組に回転因子を掛ける
		let x0r = x1r - x3i;
		let x0i = x1i + x3r;
		p3[0] = (-wk3i * x0r - wk3r * x0i) as f32;
		p3[1] = (-wk3i * x0i + wk3r * x0r) as f32;
	}
	// 中央の点=================================================================================
	let j0 = mh;
	let j1 = j0 + m;
	let j2 = j1 + m;
	let j3 = j2 + m;
	let x0r = g(a, j0) + g(a, j2);
	let x0i = g(a, j0 + 1) + g(a, j2 + 1);
	let x1r = r(g(a, j0) - g(a, j2));
	let x1i = r(g(a, j0 + 1) - g(a, j2 + 1));
	let x2r = r(g(a, j1) + g(a, j3));
	let x2i = r(g(a, j1 + 1) + g(a, j3 + 1));
	let x3r = r(g(a, j1) - g(a, j3));
	let x3i = r(g(a, j1 + 1) - g(a, j3 + 1));
	a[j0] = x0r as f32;
	a[j0 + 1] = x0i as f32;
	a[j1] = x2r as f32;
	a[j1 + 1] = x2i as f32;
	let x0r = x1r + x3i;
	let x0i = x1i - x3r;
	a[j2] = (wn4r * (x0r + x0i)) as f32;
	a[j2 + 1] = (wn4r * (x0i - x0r)) as f32;
	let x0r = x1r - x3i;
	let x0i = x1i + x3r;
	a[j3] = (-wn4r * (x0r - x0i)) as f32;
	a[j3 + 1] = (-wn4r * (x0i + x0r)) as f32;
}

//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
// [関数]	forward_fixed
// [機能]	順変換の末端の段。固定の大きさの組ごとに処理する
// [引数]	n	: a の要素数(実部と虚部を合わせた数)
//			a	: データ(実部と虚部の交互)。結果で上書きする
//			w	: 回転因子の表の、この段で使う位置
// [戻値]	なし
// [備考]	なし
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
fn forward_fixed(n: usize, a: &mut [f32], w: &[f32]) {
	let wn4r = g(w, 1);
	// 32要素以上の場合の、回転因子を掛ける段===================================================
	if n >= 32 {
		let half = wn4r * g(w, 2);
		let wk1i = r(half);
		let wk1r = r(half + g(w, 2));
		let mut k = 32;
		while k <= n {
			for j in (k - 32..n).step_by(2 * k) {
				let p = at_mut::<32>(a, j);
				// 4組の和と差。float どうしの加減算は、double で計算して丸めた値と同じ
				let (mut low, mut high) = ([0.0f32; 8], [0.0f32; 8]);
				for i in 0..8 {
					low[i] = p[i] - p[i + 16];
					high[i] = p[i + 8] - p[i + 24];
					p[i] += p[i + 16];
					p[i + 8] += p[i + 24];
				}
				// 組の 1 番目のバタフライ------------------------------------------------------
				let x1r = f64::from(low[0]);
				let x1i = f64::from(low[1]);
				let x3r = f64::from(high[0]);
				let x3i = f64::from(high[1]);
				p[16] = x1r as f32;
				p[17] = x1i as f32;
				p[24] = (-x3i) as f32;
				p[25] = x3r as f32;
				// 組の 2 番目のバタフライ------------------------------------------------------
				let x1r = f64::from(low[2]);
				let x1i = f64::from(low[3]);
				let x3r = f64::from(high[2]);
				let x3i = f64::from(high[3]);
				p[18] = (wk1r * x1r - wk1i * x1i) as f32;
				p[19] = (wk1r * x1i + wk1i * x1r) as f32;
				p[26] = (-wk1i * x3r - wk1r * x3i) as f32;
				p[27] = (-wk1i * x3i + wk1r * x3r) as f32;
				// 組の 3 番目のバタフライ------------------------------------------------------
				let x1r = f64::from(low[4]);
				let x1i = f64::from(low[5]);
				let x3r = f64::from(high[4]);
				let x3i = f64::from(high[5]);
				p[20] = (wn4r * (x1r - x1i)) as f32;
				p[21] = (wn4r * (x1i + x1r)) as f32;
				p[28] = (-wn4r * (x3r + x3i)) as f32;
				p[29] = (-wn4r * (x3i - x3r)) as f32;
				// 組の 4 番目のバタフライ------------------------------------------------------
				let x1r = f64::from(low[6]);
				let x1i = f64::from(low[7]);
				let x3r = f64::from(high[6]);
				let x3i = f64::from(high[7]);
				p[22] = (wk1i * x1r - wk1r * x1i) as f32;
				p[23] = (wk1i * x1i + wk1r * x1r) as f32;
				p[30] = (-wk1r * x3r - wk1i * x3i) as f32;
				p[31] = (-wk1r * x3i + wk1i * x3r) as f32;
			}
			k <<= 2;
		}
	}
	// 16要素ごとの最後の段=====================================================================
	for j in (0..n).step_by(16) {
		let p = at_mut::<16>(a, j);
		// 前半の4点----------------------------------------------------------------------------
		let x0r = g(p, 0) + g(p, 8);
		let x0i = r(g(p, 1) + g(p, 9));
		let x1r = r(g(p, 0) - g(p, 8));
		let x1i = r(g(p, 1) - g(p, 9));
		let x2r = g(p, 4) + g(p, 12);
		let x2i = r(g(p, 5) + g(p, 13));
		let x3r = r(g(p, 4) - g(p, 12));
		let x3i = r(g(p, 5) - g(p, 13));
		let y0r = r(x0r + x2r);
		let y0i = r(x0i + x2i);
		let y2r = x0r - x2r;
		let y2i = r(x0i - x2i);
		let y1r = x1r - x3i;
		let y1i = r(x1i + x3r);
		let y3r = r(x1r + x3i);
		let y3i = r(x1i - x3r);
		// 後半の4点----------------------------------------------------------------------------
		let x0r = g(p, 2) + g(p, 10);
		let x0i = r(g(p, 3) + g(p, 11));
		let x1r = r(g(p, 2) - g(p, 10));
		let x1i = r(g(p, 3) - g(p, 11));
		let x2r = g(p, 6) + g(p, 14);
		let x2i = r(g(p, 7) + g(p, 15));
		let x3r = r(g(p, 6) - g(p, 14));
		let x3i = r(g(p, 7) - g(p, 15));
		let y4r = r(x0r + x2r);
		let y4i = r(x0i + x2i);
		let y6r = r(x0r - x2r);
		let y6i = r(x0i - x2i);
		let x0r = x1r - x3i;
		let x0i = x1i + x3r;
		let x2r = r(x1r + x3i);
		let x2i = r(x1i - x3r);
		let y5r = r(wn4r * (x0r - x0i));
		let y5i = r(wn4r * (x0r + x0i));
		let y7r = r(wn4r * (x2r - x2i));
		let y7i = r(wn4r * (x2r + x2i));
		p[8] = (y1r + y5r) as f32;
		p[9] = (y1i + y5i) as f32;
		p[10] = (y1r - y5r) as f32;
		p[11] = (y1i - y5i) as f32;
		p[12] = (y3r - y7i) as f32;
		p[13] = (y3i + y7r) as f32;
		p[14] = (y3r + y7i) as f32;
		p[15] = (y3i - y7r) as f32;
		p[0] = (y0r + y4r) as f32;
		p[1] = (y0i + y4i) as f32;
		p[2] = (y0r - y4r) as f32;
		p[3] = (y0i - y4i) as f32;
		p[4] = (y2r - y6i) as f32;
		p[5] = (y2i + y6r) as f32;
		p[6] = (y2r + y6i) as f32;
		p[7] = (y2i - y6r) as f32;
	}
}

//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
// [関数]	inverse_fixed
// [機能]	逆変換の末端の段。固定の大きさの組ごとに処理する
// [引数]	n	: a の要素数(実部と虚部を合わせた数)
//			a	: データ(実部と虚部の交互)。結果で上書きする
//			w	: 回転因子の表の、この段で使う位置
// [戻値]	なし
// [備考]	なし
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
fn inverse_fixed(n: usize, a: &mut [f32], w: &[f32]) {
	let wn4r = g(w, 1);
	// 32要素以上の場合の、回転因子を掛ける段===================================================
	if n >= 32 {
		let half = wn4r * g(w, 2);
		let wk1i = r(half);
		let wk1r = r(half + g(w, 2));
		let mut k = 32;
		while k <= n {
			for j in (k - 32..n).step_by(2 * k) {
				let p = at_mut::<32>(a, j);
				// 4組の和と差。float どうしの加減算は、double で計算して丸めた値と同じ
				let (mut low, mut high) = ([0.0f32; 8], [0.0f32; 8]);
				for i in 0..8 {
					low[i] = p[i] - p[i + 16];
					high[i] = p[i + 8] - p[i + 24];
					p[i] += p[i + 16];
					p[i + 8] += p[i + 24];
				}
				// 組の 1 番目のバタフライ------------------------------------------------------
				let x1r = f64::from(low[0]);
				let x1i = f64::from(low[1]);
				let x3r = f64::from(high[0]);
				let x3i = f64::from(high[1]);
				p[16] = x1r as f32;
				p[17] = x1i as f32;
				p[24] = x3i as f32;
				p[25] = (-x3r) as f32;
				// 組の 2 番目のバタフライ------------------------------------------------------
				let x1r = f64::from(low[2]);
				let x1i = f64::from(low[3]);
				let x3r = f64::from(high[2]);
				let x3i = f64::from(high[3]);
				p[18] = (wk1r * x1r + wk1i * x1i) as f32;
				p[19] = (wk1r * x1i - wk1i * x1r) as f32;
				p[26] = (-wk1i * x3r + wk1r * x3i) as f32;
				p[27] = (-wk1i * x3i - wk1r * x3r) as f32;
				// 組の 3 番目のバタフライ------------------------------------------------------
				let x1r = f64::from(low[4]);
				let x1i = f64::from(low[5]);
				let x3r = f64::from(high[4]);
				let x3i = f64::from(high[5]);
				p[20] = (wn4r * (x1r + x1i)) as f32;
				p[21] = (wn4r * (x1i - x1r)) as f32;
				p[28] = (-wn4r * (x3r - x3i)) as f32;
				p[29] = (-wn4r * (x3i + x3r)) as f32;
				// 組の 4 番目のバタフライ------------------------------------------------------
				let x1r = f64::from(low[6]);
				let x1i = f64::from(low[7]);
				let x3r = f64::from(high[6]);
				let x3i = f64::from(high[7]);
				p[22] = (wk1i * x1r + wk1r * x1i) as f32;
				p[23] = (wk1i * x1i - wk1r * x1r) as f32;
				p[30] = (-wk1r * x3r + wk1i * x3i) as f32;
				p[31] = (-wk1r * x3i - wk1i * x3r) as f32;
			}
			k <<= 2;
		}
	}
	// 16要素ごとの最後の段=====================================================================
	for j in (0..n).step_by(16) {
		let p = at_mut::<16>(a, j);
		// 前半の4点----------------------------------------------------------------------------
		let x0r = g(p, 0) + g(p, 8);
		let x0i = r(g(p, 1) + g(p, 9));
		let x1r = r(g(p, 0) - g(p, 8));
		let x1i = r(g(p, 1) - g(p, 9));
		let x2r = g(p, 4) + g(p, 12);
		let x2i = r(g(p, 5) + g(p, 13));
		let x3r = r(g(p, 4) - g(p, 12));
		let x3i = r(g(p, 5) - g(p, 13));
		let y0r = r(x0r + x2r);
		let y0i = r(x0i + x2i);
		let y2r = x0r - x2r;
		let y2i = r(x0i - x2i);
		let y1r = x1r + x3i;
		let y1i = r(x1i - x3r);
		let y3r = r(x1r - x3i);
		let y3i = r(x1i + x3r);
		// 後半の4点----------------------------------------------------------------------------
		let x0r = g(p, 2) + g(p, 10);
		let x0i = r(g(p, 3) + g(p, 11));
		let x1r = r(g(p, 2) - g(p, 10));
		let x1i = r(g(p, 3) - g(p, 11));
		let x2r = g(p, 6) + g(p, 14);
		let x2i = r(g(p, 7) + g(p, 15));
		let x3r = r(g(p, 6) - g(p, 14));
		let x3i = r(g(p, 7) - g(p, 15));
		let y4r = r(x0r + x2r);
		let y4i = r(x0i + x2i);
		let y6r = r(x0r - x2r);
		let y6i = r(x0i - x2i);
		let x0r = x1r + x3i;
		let x0i = x1i - x3r;
		let x2r = r(x1r - x3i);
		let x2i = r(x1i + x3r);
		let y5r = r(wn4r * (x0r + x0i));
		let y5i = r(wn4r * (x0i - x0r));
		let y7r = r(wn4r * (x2r + x2i));
		let y7i = r(wn4r * (x2i - x2r));
		p[8] = (y1r + y5r) as f32;
		p[9] = (y1i + y5i) as f32;
		p[10] = (y1r - y5r) as f32;
		p[11] = (y1i - y5i) as f32;
		p[12] = (y3r + y7i) as f32;
		p[13] = (y3i - y7r) as f32;
		p[14] = (y3r - y7i) as f32;
		p[15] = (y3i + y7r) as f32;
		p[0] = (y0r + y4r) as f32;
		p[1] = (y0i + y4i) as f32;
		p[2] = (y0r - y4r) as f32;
		p[3] = (y0i - y4i) as f32;
		p[4] = (y2r + y6i) as f32;
		p[5] = (y2i - y6r) as f32;
		p[6] = (y2r - y6i) as f32;
		p[7] = (y2i + y6r) as f32;
	}
}

//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
// [関数]	forward_complex
// [機能]	順変換の複素FFTを、大きさに応じて分割して実行する
// [引数]	n	: a の要素数(実部と虚部を合わせた数)
//			a	: データ(実部と虚部の交互)。結果で上書きする
//			nw	: 回転因子の表の大きさ
//			w	: 回転因子の表
// [戻値]	なし
// [備考]	なし
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
fn forward_complex(n: usize, a: &mut [f32], nw: usize, w: &[f32]) {
	let m = n >> 2;
	let m2 = 2 * m;
	// 大きいときは、1段処理して再帰で分割する
	if n > RECURSIVE_N {
		if m2 > nw {
			forward_first(n, a, w);
		} else {
			forward_middle(n, a, &w[nw - m2..]);
		}
		forward_complex(m2, a, nw, w);
		forward_complex(m, &mut a[m2..], nw, w);
		forward_complex(m, &mut a[m2 + m..], nw, w);
	} else if n > 32 {
		// 中くらいの大きさは、再帰せずに段を順に処理する
		if m2 > nw {
			forward_first(n, a, w);
		} else {
			forward_middle(n, a, &w[nw - m2..]);
		}
		if m2 > 32 {
			forward_middle(m2, a, &w[nw - m..]);
			let mut l = m;
			while l > 32 {
				let mut k = l;
				while k <= n {
					for j in (k - l..n).step_by(2 * k) {
						forward_middle(l, &mut a[j..], &w[nw - (l >> 1)..]);
					}
					k <<= 2;
				}
				l >>= 1;
			}
		}
		forward_fixed(n, a, &w[nw - 8..]);
	} else if n > 8 {
		// 小さいときは、末端の段だけ
		forward_fixed(n, a, &w[nw - m..]);
	} else {
		forward_last8(n, a);
	}
}

//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
// [関数]	inverse_complex
// [機能]	逆変換の複素FFTを、大きさに応じて分割して実行する
// [引数]	n	: a の要素数(実部と虚部を合わせた数)
//			a	: データ(実部と虚部の交互)。結果で上書きする
//			nw	: 回転因子の表の大きさ
//			w	: 回転因子の表
// [戻値]	なし
// [備考]	なし
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
fn inverse_complex(n: usize, a: &mut [f32], nw: usize, w: &[f32]) {
	let m = n >> 2;
	let m2 = 2 * m;
	// 大きいときは、1段処理して再帰で分割する
	if n > RECURSIVE_N {
		if m2 > nw {
			inverse_first(n, a, w);
		} else {
			inverse_middle(n, a, &w[nw - m2..]);
		}
		inverse_complex(m2, a, nw, w);
		inverse_complex(m, &mut a[m2..], nw, w);
		inverse_complex(m, &mut a[m2 + m..], nw, w);
	} else if n > 32 {
		// 中くらいの大きさは、再帰せずに段を順に処理する
		if m2 > nw {
			inverse_first(n, a, w);
		} else {
			inverse_middle(n, a, &w[nw - m2..]);
		}
		if m2 > 32 {
			inverse_middle(m2, a, &w[nw - m..]);
			let mut l = m;
			while l > 32 {
				let mut k = l;
				while k <= n {
					for j in (k - l..n).step_by(2 * k) {
						inverse_middle(l, &mut a[j..], &w[nw - (l >> 1)..]);
					}
					k <<= 2;
				}
				l >>= 1;
			}
		}
		inverse_fixed(n, a, &w[nw - 8..]);
	} else if n > 8 {
		// 小さいときは、末端の段だけ
		inverse_fixed(n, a, &w[nw - m..]);
	} else {
		inverse_last8(n, a);
	}
}

//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
// [関数]	forward_real
// [機能]	順変換の後処理。複素FFTの結果を実数列の結果にする
// [引数]	n	: a の要素数(実部と虚部を合わせた数)
//			a	: データ(実部と虚部の交互)。結果で上書きする
//			nc	: 表 c の大きさ
//			c	: FftMakect の表
// [戻値]	なし
// [備考]	なし
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
fn forward_real(n: usize, a: &mut [f32], nc: usize, c: &[f32]) {
	let m = n >> 1;
	let ks = 2 * nc / m;
	let mut kk = 0;
	let (front, back) = a[..n].split_at_mut(m);
	let (front, back) = (front.as_chunks_mut::<2>().0, back.as_chunks_mut::<2>().0);
	for i in 1..m / 2 {
		let (p, q) = (&mut front[i], &mut back[m / 2 - i]);
		kk += ks;
		let wkr = 0.5 - g(c, nc - kk);
		let wki = g(c, kk);
		let xr = g(p, 0) - g(q, 0);
		let xi = g(p, 1) + g(q, 1);
		let yr = r(wkr * xr - wki * xi);
		let yi = wkr * xi + wki * xr;
		p[0] = (g(p, 0) - yr) as f32;
		p[1] = (g(p, 1) - yi) as f32;
		q[0] = (g(q, 0) + yr) as f32;
		q[1] = (g(q, 1) - yi) as f32;
	}
}

//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
// [関数]	inverse_real
// [機能]	逆変換の前処理。実数列の結果を複素FFTの入力にする
// [引数]	n	: a の要素数(実部と虚部を合わせた数)
//			a	: データ(実部と虚部の交互)。結果で上書きする
//			nc	: 表 c の大きさ
//			c	: FftMakect の表
// [戻値]	なし
// [備考]	なし
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
fn inverse_real(n: usize, a: &mut [f32], nc: usize, c: &[f32]) {
	let m = n >> 1;
	let ks = 2 * nc / m;
	let mut kk = 0;
	let (front, back) = a[..n].split_at_mut(m);
	let (front, back) = (front.as_chunks_mut::<2>().0, back.as_chunks_mut::<2>().0);
	for i in 1..m / 2 {
		let (p, q) = (&mut front[i], &mut back[m / 2 - i]);
		kk += ks;
		let wkr = 0.5 - g(c, nc - kk);
		let wki = g(c, kk);
		let xr = g(p, 0) - g(q, 0);
		let xi = g(p, 1) + g(q, 1);
		let yr = r(wkr * xr + wki * xi);
		let yi = wkr * xi - wki * xr;
		p[0] = (g(p, 0) - yr) as f32;
		p[1] = (g(p, 1) - yi) as f32;
		q[0] = (g(q, 0) + yr) as f32;
		q[1] = (g(q, 1) - yi) as f32;
	}
}

//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
// [関数]	transform
// [機能]	単精度の実数FFTを行う
// [引数]	a		: データ。点数は 2 の累乗(2以上)。結果で上書きする
//			inverse	: true:逆変換。結果を点数の半分で割る
//			w		: 回転因子の表(FftMakewt)。点数の 1/4 個
//			c		: 実数FFTの前後処理の表(FftMakect)。点数の 1/4 個
// [戻値]	点数が合わなければエラー(データは変えない)
// [備考]	変換後の並びは [2k]=実部、[2k+1]=虚部。[1] には最高周波数の実部が入る
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
pub fn transform(a: &mut [f32], inverse: bool, w: &[f32], c: &[f32]) -> Result<(), DataError> {
	let n = a.len();
	let quarter = n / 4;
	if n < 2 || !n.is_power_of_two() || w.len() != quarter || c.len() != quarter {
		return Err(DataError::BadRange);
	}
	if !inverse {
		if n >= 4 {
			forward_complex(n, a, quarter, w);
		}
		if n > 4 {
			bit_reverse(a);
			forward_real(n, a, quarter, c);
		}
		let difference = g(a, 0) - g(a, 1);
		a[0] = (g(a, 0) + g(a, 1)) as f32;
		a[1] = difference as f32;
	} else {
		let half = 0.5 * (g(a, 0) - g(a, 1));
		a[1] = half as f32;
		a[0] = (g(a, 0) - half) as f32;
		if n > 4 {
			inverse_real(n, a, quarter, c);
		}
		if n >= 4 {
			inverse_complex(n, a, quarter, w);
		}
		if n > 4 {
			bit_reverse(a);
		}
		// 点数の半分で割る。2 の累乗なので、逆数を掛けても同じ値になる
		let scale = 1.0 / (n / 2) as f32;
		for x in a {
			*x *= scale;
		}
	}
	Ok(())
}
