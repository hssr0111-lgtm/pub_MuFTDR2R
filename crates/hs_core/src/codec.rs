//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
//	装置		:	MuFTDR2R 時系列データ表示・解析（データ・計算）
//	ファイル名	:	codec.rs
//	目的		:	NIFSQ8圧縮と復号の1ステップ分。C++版の HsNifsq8 の EncodeStep、DecodeStep と同じ
//	原典		:	NIFSqueeze Library 2.02
//					This is free software.	Feel free to modify/redistribute it.
//					Copyright (c) 1997-1998 Haruhiko Okumura <okumura@matsusaka-u.ac.jp>
//	作成		:	2026/12/27	渡辺　裕朗
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++

// 絶対値の履歴の長さ [ステップ]
const HISTORY: usize = 16;
// 1語の復号で読む可能性がある大きさ [byte]。これより残りが少なければ、読み足してもらう。
// 読みすぎた4byteまでは戻すので、読込バッファーは 16byte 以上にすること
const MAX_READ: usize = 6;
// 1語の圧縮で書く可能性がある語数
const MAX_WRITE: usize = 3;

// 履歴の和の大きさから木の番号を決めるしきい値。原典の threshold[] を履歴長の単位に切り上げた値
const THRESHOLD: [u32; 33] = [
	0, 14, 23, 38, 61, 76, 100, 164, 204, 302, 398, 452, 609, 795, 911, 1217, 1585, 1821, 2433, 3170, 3642, 4866,
	6817, 9731, 13634, 19462, 27267, 38922, 54499, 77221, 103706, 154499, 207726,
];

// 木の番号と差分のビット数から符号長を引く表
const CODE_LEN: [[u8; 16]; 32] = [
	[1, 2, 3, 4, 6, 7, 8, 8, 8, 8, 8, 8, 8, 8, 8, 8],
	[2, 1, 3, 4, 6, 7, 8, 8, 8, 8, 8, 8, 8, 8, 8, 8],
	[2, 2, 2, 3, 4, 6, 7, 7, 8, 8, 8, 8, 8, 8, 8, 8],
	[3, 2, 2, 2, 4, 6, 7, 7, 8, 8, 8, 8, 8, 8, 8, 8],
	[4, 2, 2, 2, 3, 6, 7, 7, 8, 8, 8, 8, 8, 8, 8, 8],
	[3, 3, 2, 2, 3, 4, 6, 6, 8, 8, 8, 8, 8, 8, 8, 8],
	[4, 3, 3, 2, 2, 3, 6, 6, 8, 8, 8, 8, 8, 8, 8, 8],
	[4, 4, 3, 2, 2, 3, 4, 5, 8, 8, 8, 8, 8, 8, 8, 8],
	[6, 4, 3, 3, 2, 2, 3, 6, 8, 8, 8, 8, 8, 8, 8, 8],
	[5, 4, 4, 3, 2, 2, 3, 4, 8, 8, 8, 8, 8, 8, 8, 8],
	[5, 4, 4, 3, 3, 2, 2, 4, 8, 8, 8, 8, 8, 8, 8, 8],
	[6, 5, 5, 3, 3, 2, 2, 3, 6, 7, 8, 8, 8, 8, 8, 8],
	[6, 6, 4, 4, 3, 2, 2, 3, 4, 7, 8, 8, 8, 8, 8, 8],
	[6, 6, 4, 4, 3, 3, 2, 2, 4, 7, 8, 8, 8, 8, 8, 8],
	[7, 6, 5, 5, 3, 3, 2, 2, 3, 6, 8, 8, 8, 8, 8, 8],
	[7, 6, 6, 4, 4, 3, 2, 2, 3, 4, 8, 8, 8, 8, 8, 8],
	[8, 6, 6, 4, 4, 3, 3, 2, 2, 4, 7, 8, 8, 8, 8, 8],
	[8, 7, 6, 5, 5, 3, 3, 2, 2, 3, 6, 8, 8, 8, 8, 8],
	[8, 7, 6, 6, 4, 4, 3, 2, 2, 3, 4, 8, 8, 8, 8, 8],
	[8, 8, 6, 6, 4, 4, 3, 3, 2, 2, 4, 7, 8, 8, 8, 8],
	[8, 8, 7, 6, 5, 5, 3, 3, 2, 2, 3, 6, 8, 8, 8, 8],
	[8, 8, 7, 6, 6, 4, 4, 3, 2, 2, 3, 4, 8, 8, 8, 8],
	[8, 8, 8, 7, 6, 5, 5, 3, 3, 2, 2, 3, 6, 8, 8, 8],
	[8, 8, 8, 7, 6, 6, 4, 4, 3, 2, 2, 3, 4, 8, 8, 8],
	[8, 8, 8, 8, 7, 6, 5, 5, 3, 3, 2, 2, 3, 6, 8, 8],
	[8, 8, 8, 8, 7, 6, 6, 4, 4, 3, 2, 2, 3, 4, 8, 8],
	[8, 8, 8, 8, 8, 7, 6, 5, 5, 3, 3, 2, 2, 3, 6, 8],
	[8, 8, 8, 8, 8, 7, 6, 6, 4, 4, 3, 2, 2, 3, 4, 8],
	[8, 8, 8, 8, 8, 8, 7, 6, 5, 5, 3, 3, 2, 2, 3, 6],
	[8, 8, 8, 8, 8, 8, 7, 6, 6, 4, 4, 3, 2, 2, 3, 4],
	[8, 8, 8, 8, 8, 8, 8, 8, 6, 6, 4, 3, 3, 2, 2, 3],
	[8, 8, 8, 8, 8, 8, 8, 8, 7, 7, 6, 4, 3, 2, 2, 2],
];

// 木の番号と差分のビット数から符号を引く表と、木の番号と先頭8bitから差分のビット数を引く表。符号は短い順に割り当てる
static TABLES: ([[u8; 16]; 32], [[u8; 256]; 32]) = make_tables();

const fn make_tables() -> ([[u8; 16]; 32], [[u8; 256]; 32]) {
	let (mut codes, mut lookup) = ([[0; 16]; 32], [[0; 256]; 32]);
	let mut k = 0;
	while k < 32 {
		let (mut code, mut len) = (0usize, 1);
		while len <= 8 {
			let mut b = 0;
			while b < 16 {
				if CODE_LEN[k][b] == len {
					codes[k][b] = (code >> (8 - len)) as u8;
					let end = code + (0x100 >> len);
					while code < end {
						lookup[k][code] = b as u8;
						code += 1;
					}
				}
				b += 1;
			}
			len += 1;
		}
		k += 1;
	}
	(codes, lookup)
}

//---------------------------------------------------------------------------------------------------------------------
//	目的:	1チャンネル分の状態。C++版の CHANNEL と同じ並び
//---------------------------------------------------------------------------------------------------------------------
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct State {
	pub sum: [u32; 3],                // 1～3次差分の絶対値の、履歴内の合計
	pub history: [[u16; HISTORY]; 3], // 1～3次差分の絶対値の履歴
	pub data: u16,                    // 前のステップの値
	pub diff1: u16,                   // 前のステップの1次差分。65536 を法とする
	pub diff2: u16,                   // 前のステップの2次差分
	pub tree: u8,                     // 前に使った木の番号
}

impl State {
	pub const NEW: Self = Self {
		sum: [0; 3],
		history: [[0; HISTORY]; 3],
		data: 0,
		diff1: 0,
		diff2: 0,
		tree: 31,
	};

	// 使う次数(0～2 が 1～3次差分)と、木を選ぶ大きさ。直近の差分の和が最も小さい次数で符号化する
	#[inline(always)]
	fn select_order(&self, step: i64) -> (usize, u32) {
		let [a, b, c] = self.sum;
		let order = if a <= b {
			0
		} else if b <= c {
			1
		} else {
			2
		};
		let z = self.sum[order];
		// 始めの HISTORY ステップは、たまった数で換算する
		match step {
			..=1 => (order, THRESHOLD[32]),
			2..=16 => (order, z.wrapping_mul(16) / (step - 1) as u32),
			_ => (order, z),
		}
	}

	// 前の木から、z に合う木を探す。z は THRESHOLD[32] 未満
	#[inline(always)]
	fn select_tree(&mut self, z: u32) -> usize {
		let mut k = usize::from(self.tree & 31);
		// & 31 で値は変わらない。添字の検査を省くため
		while z < THRESHOLD[k] {
			k = (k - 1) & 31;
		}
		while z >= THRESHOLD[k + 1] {
			k = (k + 1) & 31;
		}
		self.tree = k as u8;
		k
	}

	// 履歴がすべて 0 で、値が変わらない状態が続いていれば true。直前の差分も 0 になっている。
	//このとき差分が 0 なら、木の番号のほかは更新しても変わらない
	#[inline(always)]
	fn is_still(&self, step: i64) -> bool {
		self.sum == [0; 3] && step > 1
	}

	// 絶対値の履歴と合計を更新する
	#[inline(always)]
	fn update(&mut self, slot: usize, diffs: [u16; 3]) {
		for n in 0..3 {
			let abs = (diffs[n] as i16).unsigned_abs();
			let old = &mut self.history[n][slot % HISTORY];
			self.sum[n] = self.sum[n].wrapping_add(abs.into()).wrapping_sub((*old).into());
			*old = abs;
		}
	}
}

//---------------------------------------------------------------------------------------------------------------------
//	目的:	復号の結果
//---------------------------------------------------------------------------------------------------------------------
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decoded {
	Step,        // 1ステップ復号できた
	End,         // 正規の終端符号
	Exhausted,   // 終端符号の前にデータが尽きた
	FormatError, // 符号が正しくない
	More,        // 読み足しが要る。続きは first から
}

//---------------------------------------------------------------------------------------------------------------------
//	目的:	復号するビット列の読み出し。上位から詰める
//---------------------------------------------------------------------------------------------------------------------
pub struct BitReader<'a> {
	pub src: &'a [u8], // 読込バッファーの有効な部分
	pub pos: usize,    // 次の位置 [byte]
	pub swap: bool,    // true:語の上下の byte を入れ替える
	pub eof: bool,     // true:この後のデータはない
	pub buf: u64,      // ビットバッファー。上位から詰める。未使用の下位は0
	pub count: u32,    // ビットバッファー内の未使用の bit 数。渡すときは 16 未満
}

impl BitReader<'_> {
	// 残りが少なく、読み足せるなら true
	fn needs_more(&self) -> bool {
		!self.eof && self.src.len().saturating_sub(self.pos) < MAX_READ
	}

	// 1語の復号に使う 25bit 以上を用意する。足りなくても失敗にしない。末尾の端数1byteは使わない
	#[inline(always)]
	fn fill(&mut self) {
		if self.count >= 32 {
			return;
		}
		if let Some(&chunk) = self.src.get(self.pos..).and_then(|s| s.first_chunk::<4>()) {
			let words = if self.swap {
				u32::from_be_bytes(chunk)
			} else {
				u32::from_le_bytes(chunk).rotate_left(16)
			};
			self.pos += 4;
			self.buf |= u64::from(words) << (32 - self.count);
			self.count += 32;
		} else if let Some(&chunk) = self.src.get(self.pos..).and_then(|s| s.first_chunk::<2>()) {
			let word = if self.swap {
				u16::from_be_bytes(chunk)
			} else {
				u16::from_le_bytes(chunk)
			};
			self.pos += 2;
			self.buf |= u64::from(word) << (48 - self.count);
			self.count += 16;
		}
	}

	// 使わなかった語を読込バッファーに戻す。残りは 16bit 未満になる
	fn give_back(&mut self) {
		self.pos -= (self.count / 16 * 2) as usize;
		self.count %= 16;
		self.buf &= !(u64::MAX >> self.count);
	}

	// 上位の bits を捨てる。残りが足りなければ None
	#[inline(always)]
	fn dump(&mut self, bits: u32) -> Option<()> {
		self.count = self.count.checked_sub(bits)?;
		self.buf <<= bits;
		Some(())
	}

	// bits(1～16)を取り出す。残りが足りなければ None
	#[inline(always)]
	fn get(&mut self, bits: u32) -> Option<u32> {
		let value = (self.buf >> (64 - bits)) as u32;
		self.dump(bits)?;
		Some(value)
	}

	// 1語分の差分を復号する。下位16bitが差分で、終端符号なら true が付く
	#[inline(always)]
	fn difference(&mut self, state: &mut State, z: u32) -> Option<(u32, bool)> {
		self.fill();
		if z >= THRESHOLD[32] {
			// z が大きいときは、16bit をそのまま読む
			let d = self.get(16)?;
			let end = d == 0x8000 && self.get(1)? != 0;
			state.tree = 31;
			return Some((d, end));
		}
		// 符号から差分のビット数を引く
		let k = state.select_tree(z);
		let b = usize::from(TABLES.1[k][(self.buf >> 56) as usize]);
		self.dump(CODE_LEN[k][b & 15].into())?;
		if b == 0 {
			return Some((0, false));
		}
		let mask = 1u32 << (b - 1);
		let d = self.get(b as u32)?;
		if d & mask != 0 {
			// 最上位が1なら負
			let extra = if d == 32767 { self.get(1)? } else { 0 };
			Some((d.wrapping_neg().wrapping_sub(extra), false))
		} else {
			let d = d | mask;
			let end = d == 32767 && self.get(1)? != 0;
			Some((d, end))
		}
	}
}

//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
// [関数]	decode_step
// [機能]	1ステップを復号する
// [引数]	reader	: ビット列
//			states	: チャンネルごとの状態
//			step	: 復号したステップ数
//			first	: 始める語の番号。最初は 0 で、More のときは続きの番号になる
//			out		: 出力先。states と同じ数
// [戻値]	結果。Step 以外のときの出力先の内容は使わない
// [備考]	なし
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
pub fn decode_step(
	reader: &mut BitReader,
	states: &mut [State],
	step: i64,
	first: &mut usize,
	out: &mut [u16],
) -> Decoded {
	let result = decode_words(reader, states, step, first, out);
	reader.give_back();
	result
}

// 1ステップの全部の語を復号する。読みすぎた語は戻さない
fn decode_words(
	reader: &mut BitReader,
	states: &mut [State],
	step: i64,
	first: &mut usize,
	out: &mut [u16],
) -> Decoded {
	let slot = step as usize % HISTORY;
	for (i, (s, o)) in states.iter_mut().zip(out).enumerate().skip(*first) {
		if reader.needs_more() {
			*first = i;
			return Decoded::More;
		}
		let still = s.is_still(step);
		let (order, z) = s.select_order(step);
		let Some((d, end)) = reader.difference(s, z) else {
			return Decoded::Exhausted;
		};
		if end {
			// 終端符号はステップの区切りにだけ書かれる
			return if i == 0 { Decoded::End } else { Decoded::FormatError };
		}
		if still && d == 0 {
			*o = s.data;
			continue;
		}
		// 次数に応じて 1～3次の差分を組み立てる----------------------------------------------------
		let v = d as u16;
		let (d1, d2, d3) = match order {
			0 => {
				let d2 = v.wrapping_sub(s.diff1);
				(v, d2, d2.wrapping_sub(s.diff2))
			}
			1 => (v.wrapping_add(s.diff1), v, v.wrapping_sub(s.diff2)),
			_ => {
				let d2 = v.wrapping_add(s.diff2);
				(d2.wrapping_add(s.diff1), d2, v)
			}
		};
		// 前の値に1次差分を足して値にする
		s.data = s.data.wrapping_add(d1);
		*o = s.data;
		let diffs = if step == 0 { [0; 3] } else { [d1, d2, d3] };
		(s.diff1, s.diff2) = (diffs[0], diffs[1]);
		s.update(slot, diffs);
	}
	*first = 0;
	Decoded::Step
}

//---------------------------------------------------------------------------------------------------------------------
//	目的:	圧縮したビット列の書き込み。16bitの語の上位から詰める
//---------------------------------------------------------------------------------------------------------------------
pub struct BitWriter<'a> {
	pub io: &'a mut [u16], // 書込バッファー。まだ書いていない部分は 0
	pub pos: usize,        // 書込み中の語の位置
	pub free: u32,         // 書込み中の語の空きbit数。1～16
}

//---------------------------------------------------------------------------------------------------------------------
//	目的:	書きかけの語を持ち、語がそろったときだけ書込バッファーに書く
//---------------------------------------------------------------------------------------------------------------------
struct Packer<'a> {
	io: &'a mut [u16], // 書込バッファー
	pos: usize,        // 書込み中の語の位置
	bits: u64,         // 出力した値。下位の count bit がまだ書いていない分
	count: u32,        // まだ書いていない bit 数。16 未満
}

impl Packer<'_> {
	// 値の下位 bits(1～32)を出力する。値の上位は 0 であること
	#[inline(always)]
	fn put(&mut self, bits: u32, value: u32) {
		self.bits = self.bits << bits | u64::from(value);
		self.count += bits;
		while self.count >= 16 {
			self.count -= 16;
			self.io[self.pos] = (self.bits >> self.count) as u16;
			self.pos += 1;
		}
	}
}

//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
// [関数]	encode_step
// [機能]	1ステップを圧縮して出力する
// [引数]	writer	: ビット列の出力先
//			states	: チャンネルごとの状態
//			step	: 圧縮したステップ数
//			first	: 始める語の番号。最初は 0 で、false のときは続きの番号になる
//			words	: 入力の語。states と同じ数
// [戻値]	true:終わり、false:書込バッファーの書き出しが要る
// [備考]	なし
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
pub fn encode_step(writer: &mut BitWriter, states: &mut [State], step: i64, first: &mut usize, words: &[u16]) -> bool {
	let slot = step as usize % HISTORY;
	let count = 16 - writer.free;
	let mut packer = Packer {
		bits: u64::from(writer.io[writer.pos]) >> writer.free,
		io: &mut *writer.io,
		pos: writer.pos,
		count,
	};
	let mut done = true;
	for (i, (s, &word)) in states.iter_mut().zip(words).enumerate().skip(*first) {
		if packer.io.len().saturating_sub(packer.pos) < MAX_WRITE {
			*first = i;
			done = false;
			break;
		}
		// 値が変わらない状態が続くときは、差分 0 の符号だけを出力する
		if word == s.data && s.is_still(step) {
			s.tree = 0;
			packer.put(CODE_LEN[0][0].into(), TABLES.0[0][0].into());
			continue;
		}
		// 1～3次の差分。次数と木を選ぶ大きさは、今の差分を履歴に入れる前の値で決める---------------
		let d1 = word.wrapping_sub(s.data);
		let d2 = d1.wrapping_sub(s.diff1);
		let d3 = d2.wrapping_sub(s.diff2);
		let (order, z) = s.select_order(step);
		let d = [d1, d2, d3][order] as i16;
		let diffs = if step == 0 { [0; 3] } else { [d1, d2, d3] };
		(s.diff1, s.diff2) = (diffs[0], diffs[1]);
		// 出力-------------------------------------------------------------------------------------
		if z < THRESHOLD[32] {
			// 差分のビット数の符号に続けて、値を出力する
			let k = s.select_tree(z);
			let b = (16 - d.unsigned_abs().leading_zeros()).min(15);
			let (len, code) = (u32::from(CODE_LEN[k][b as usize]), u32::from(TABLES.0[k][b as usize]));
			// 正の値は最上位の 1 を省く。負の値は絶対値。-32767 と -32768 は 16bit で区別する
			let (bits, value) = match d {
				i16::MIN => (16, 0xFFFF),
				-32767 => (16, 0xFFFE),
				32767 => (16, 0x3FFF << 1),
				1.. => (b, d as u32 ^ (1 << (b - 1))),
				_ => (b, d.unsigned_abs().into()),
			};
			packer.put(len + bits, code << bits | value);
		} else {
			// z が大きいときは、16bit をそのまま出力する
			packer.put(16, (d as u16).into());
			if d == i16::MIN {
				packer.put(1, 0);
			}
			s.tree = 31;
		}
		s.update(slot, diffs);
		s.data = word;
	}
	// 書きかけの語は、上位に詰めて書く
	(writer.pos, writer.free) = (packer.pos, 16 - packer.count);
	writer.io[writer.pos] = (packer.bits << writer.free) as u16;
	if done {
		*first = 0;
	}
	done
}
