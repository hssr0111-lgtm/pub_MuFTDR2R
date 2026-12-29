//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
//	装置		:	MuFTDR2R 時系列データ表示・解析（データ・計算）
//	ファイル名	:	data.rs
//	目的		:	計測データの参照。1点の読み方は C++版の CHsDataMF::GetData と CHsScaleData::GetValue に合わせる
//	作成		:	2026/12/26	渡辺　裕朗
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
use crate::axis::TimeAxis;

//---------------------------------------------------------------------------------------------------------------------
//	目的:	引数かデータの不正
//---------------------------------------------------------------------------------------------------------------------
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DataError {
	BadLayout,  // 大きさやステップ数が、記録値の並びと合わない
	BadChannel, // チャンネルの位置、ビット、遅れがデータと合わない
	BadRange,   // 表示範囲か列の数が不正
}

//---------------------------------------------------------------------------------------------------------------------
//	目的:	データの型。番号は HS_TMD_TYPE_xxx
//---------------------------------------------------------------------------------------------------------------------
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DataType {
	U16,
	S16,
	U32,
	S32,
	U8,
	S8,
	R32,
	R64,
	B8,
	B16,
	B32,
	Time,  // time_t (32bit)
	Time2, // Excelシリアル値
}

impl DataType {
	// 番号から型を得る。知らない番号は None
	pub fn from_code(code: i32) -> Option<Self> {
		Some(match code {
			0 => Self::U16,
			1 => Self::S16,
			2 => Self::U32,
			3 => Self::S32,
			4 => Self::U8,
			5 => Self::S8,
			6 => Self::R32,
			7 => Self::R64,
			10 => Self::B8,
			11 => Self::B16,
			12 => Self::B32,
			13 => Self::Time,
			14 => Self::Time2,
			_ => return None,
		})
	}

	// 1語のbyte数
	pub fn size(self) -> usize {
		match self {
			Self::U8 | Self::S8 | Self::B8 => 1,
			Self::U16 | Self::S16 | Self::B16 => 2,
			Self::U32 | Self::S32 | Self::R32 | Self::B32 | Self::Time => 4,
			Self::R64 | Self::Time2 => 8,
		}
	}

	// true:接点の型
	pub fn is_bit(self) -> bool {
		matches!(self, Self::B8 | Self::B16 | Self::B32)
	}
}

//---------------------------------------------------------------------------------------------------------------------
//	目的:	1チャンネルの位置と換算
//---------------------------------------------------------------------------------------------------------------------
#[derive(Clone, Copy, Debug)]
pub struct Channel {
	pub data_type: DataType,
	pub offset: usize,  // 1ステップ内の位置 [byte]
	pub bit: u32,       // 接点の、語を共有するチャンネルの中の順番
	pub scale_a: f64,   // 換算の傾き
	pub scale_b: f64,   // 換算の切片
	pub min_limit: f64, // 有効範囲の下限(この値は含まない)
	pub max_limit: f64, // 有効範囲の上限(この値は含まない)
	pub delay: i64,     // 遅れのステップ数
}

//---------------------------------------------------------------------------------------------------------------------
//	目的:	位置合わせされていない byte 列から読める値。並びはリトルエンディアン
//---------------------------------------------------------------------------------------------------------------------
pub(crate) trait Raw: Copy {
	const SIZE: usize; // 値のbyte数
	fn load(p: &[u8]) -> Self; // 先頭の SIZE byte を読む
	fn save(self, p: &mut [u8]); // 先頭の SIZE byte に書く
	fn to_f64(self) -> f64;
}

macro_rules! impl_raw {
	($($t:ty),*) => { $(
		impl Raw for $t {
			const SIZE: usize = size_of::<$t>();
			#[inline(always)]
			fn load(p: &[u8]) -> Self {
				let mut b = [0u8; size_of::<$t>()];
				b.copy_from_slice(&p[..size_of::<$t>()]);
				<$t>::from_le_bytes(b)
			}
			#[inline(always)]
			fn save(self, p: &mut [u8]) {
				p[..size_of::<$t>()].copy_from_slice(&self.to_le_bytes());
			}
			#[inline(always)]
			fn to_f64(self) -> f64 {
				self as f64
			}
		}
	)* };
}
impl_raw!(u8, i8, u16, i16, u32, i32, f32, f64);

//---------------------------------------------------------------------------------------------------------------------
//	目的:	型ごとに異なる処理の受け口。visit は、値の先頭から工学値を読む関数を受け取る
//---------------------------------------------------------------------------------------------------------------------
pub(crate) trait ReaderVisitor {
	type Output;
	fn visit<F: Fn(&[u8]) -> f64>(self, size: usize, read: F) -> Self::Output;
}

impl Channel {
	//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
	// [関数]	Channel::with_reader
	// [機能]	型に合った読み出しの関数を作り、visitor に渡す
	// [引数]	visitor	: 読み出しの関数を使う処理
	// [戻値]	visitor の結果
	// [備考]	型ごとに展開されるので、visitor の内側のループに型の判定が入らない
	//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
	#[inline(always)]
	pub(crate) fn with_reader<V: ReaderVisitor>(&self, visitor: V) -> V::Output {
		match self.data_type {
			DataType::U16 => self.scaled::<u16, V>(visitor),
			DataType::S16 => self.scaled::<i16, V>(visitor),
			DataType::U32 => self.scaled::<u32, V>(visitor),
			DataType::S32 => self.scaled::<i32, V>(visitor),
			DataType::U8 => self.scaled::<u8, V>(visitor),
			DataType::S8 => self.scaled::<i8, V>(visitor),
			DataType::R32 => self.scaled::<f32, V>(visitor),
			DataType::R64 => self.scaled::<f64, V>(visitor),
			DataType::B8 => self.bit::<u8, V>(visitor, self.bit, |v| v.into()),
			// B16 と B32 はバイトの並びが逆なので、ビットの位置のうちバイトの番号だけを反転する
			DataType::B16 => self.bit::<u16, V>(visitor, self.bit ^ 8, |v| v.into()),
			DataType::B32 => self.bit::<u32, V>(visitor, self.bit ^ 24, |v| v),
			// 時刻型は換算しない
			DataType::Time => visitor.visit(u32::SIZE, |p| u32::load(p).to_f64()),
			DataType::Time2 => visitor.visit(f64::SIZE, f64::load),
		}
	}

	// 整数と実数の型。換算して渡す
	#[inline(always)]
	fn scaled<T: Raw, V: ReaderVisitor>(&self, visitor: V) -> V::Output {
		let (a, b) = (self.scale_a, self.scale_b);
		visitor.visit(T::SIZE, move |p| a * T::load(p).to_f64() + b)
	}

	// 接点の型。shift は読むビットの位置(下位から数える)
	#[inline(always)]
	fn bit<T: Raw, V: ReaderVisitor>(&self, visitor: V, shift: u32, to_u32: impl Fn(T) -> u32) -> V::Output {
		let (a, b) = (self.scale_a, self.scale_b);
		visitor.visit(T::SIZE, move |p| a * f64::from((to_u32(T::load(p)) >> shift) & 1) + b)
	}

	//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
	// [関数]	Channel::store
	// [機能]	工学値を記録値にして、複数のステップに書く。C++版の CHsScaleData::SetValue と同じ
	// [引数]	raw			: 記録値の全体
	//			step_size	: 1ステップの大きさ [byte]
	//			items		: ステップの番号と工学値
	// [戻値]	なし
	// [備考]	整数型は切り捨てた値の下位を書く。実数と Excelシリアル値は換算しない。接点は 0 より大きければ 1
	//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
	pub(crate) fn store(&self, raw: &mut [u8], step_size: usize, items: impl Iterator<Item = (usize, f64)>) {
		let (a, b) = (self.scale_a, self.scale_b);
		let integer = move |x: f64| ftol((x - b) / a);
		let offset = self.offset;
		match self.data_type {
			DataType::U16 | DataType::S16 => put(raw, step_size, offset, items, |x, _| integer(x) as u16),
			DataType::U32 | DataType::S32 | DataType::Time => {
				put(raw, step_size, offset, items, |x, _| integer(x) as u32);
			}
			DataType::U8 | DataType::S8 => put(raw, step_size, offset, items, |x, _| integer(x) as u8),
			DataType::R32 => put(raw, step_size, offset, items, |x, _| x as f32),
			DataType::R64 | DataType::Time2 => put(raw, step_size, offset, items, |x, _| x),
			// 語の中のビットの位置は with_reader と同じ
			DataType::B8 => {
				let mask = 1u8 << self.bit;
				put(raw, step_size, offset, items, |x, w: u8| {
					if x > 0.0 { w | mask } else { w & !mask }
				});
			}
			DataType::B16 => {
				let mask = 1u16 << (self.bit ^ 8);
				put(raw, step_size, offset, items, |x, w: u16| {
					if x > 0.0 { w | mask } else { w & !mask }
				});
			}
			DataType::B32 => {
				let mask = 1u32 << (self.bit ^ 24);
				put(raw, step_size, offset, items, |x, w: u32| {
					if x > 0.0 { w | mask } else { w & !mask }
				});
			}
		}
	}

	// 有効範囲の中なら true。非数は false
	pub fn is_valid(&self, value: f64) -> bool {
		value > self.min_limit && value < self.max_limit
	}
}

//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
// [機能]	DataView の宣言、展開後の計測データの参照。大きさの整合は作るときに確かめる
// [備考]	周波数の違うグループの表では、位置で決まるステップの番号を、axis で行の番号に直して読む。
//			axis がなければ、ステップの番号がそのまま行の番号になる
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
#[derive(Clone, Copy, Debug)]
pub struct DataView<'a> {
	raw: &'a [u8],          // 記録値。行の数 × step_size byte
	step_size: usize,       // 1行の大きさ [byte]
	abs_steps: i64,         // 全ステップ数
	steps: i64,             // 遅れの補正で使えるステップ数。遅れの幅がデータより長いと負
	axis: Option<TimeAxis>, // 表の行の時間軸。None なら1行が1ステップ
}

// 実数を整数にする。C++版の HsFtol と同じで、非数と範囲外は 0
#[inline(always)]
pub(crate) fn ftol(d: f64) -> i64 {
	if d > -9.2e18 && d < 9.2e18 { d as i64 } else { 0 }
}

// 実数を32bitの整数にする。C++版の HsFtolInt と同じで、超えた分は下位32bit
#[inline(always)]
pub(crate) fn ftol_int(d: f64) -> i32 {
	ftol(d) as i32
}

// 各ステップの語を、工学値と今の語から作った値に書き換える
#[inline(always)]
fn put<T: Raw>(
	raw: &mut [u8],
	step_size: usize,
	offset: usize,
	items: impl Iterator<Item = (usize, f64)>,
	word: impl Fn(f64, T) -> T,
) {
	for (step, value) in items {
		let p = &mut raw[step * step_size + offset..][..T::SIZE];
		word(value, T::load(p)).save(p);
	}
}

// DataView::step_index の計算。大きさだけで決まるので、記録値を書く処理でも使う
#[inline(always)]
pub(crate) fn step_index(abs_steps: i64, steps: i64, delay: i64, pos: i64, correct: bool) -> i64 {
	let mut step = pos.clamp(i64::MIN / 2, i64::MAX / 2);
	if correct {
		if step < 0 {
			step = steps - 1;
		}
		step = (step + delay).min(steps - 1 + delay.max(0));
	}
	// 補正後に負になった位置は、最後のステップになる
	if step < 0 || step >= abs_steps {
		abs_steps - 1
	} else {
		step
	}
}

// steps の下限。遅れは32bitなので、正しいデータではこれを下回らない
const MIN_STEPS: i64 = -(1 << 40);

impl<'a> DataView<'a> {
	//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
	// [関数]	DataView::new
	// [機能]	記録値の並びを確かめて、参照を作る
	// [引数]	raw			: 記録値
	//			step_size	: 1ステップの大きさ [byte]
	//			abs_steps	: 全ステップ数
	//			steps		: 遅れの補正で使えるステップ数。abs_steps 以下。負にもなる
	// [戻値]	参照。大きさが合わなければ BadLayout
	// [備考]	なし
	//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
	pub fn new(raw: &'a [u8], step_size: usize, abs_steps: i64, steps: i64) -> Result<Self, DataError> {
		Self::with_axis(raw, step_size, abs_steps, steps, None)
	}

	// new と同じ。axis があれば、raw は axis の行の表とする
	pub fn with_axis(
		raw: &'a [u8],
		step_size: usize,
		abs_steps: i64,
		steps: i64,
		axis: Option<TimeAxis>,
	) -> Result<Self, DataError> {
		let rows = axis.map_or(abs_steps, |a| a.rows());
		let needed = usize::try_from(rows).ok().and_then(|n| n.checked_mul(step_size));
		if step_size == 0 || !(MIN_STEPS..=abs_steps).contains(&steps) || needed.is_none_or(|n| n > raw.len()) {
			return Err(DataError::BadLayout);
		}
		Ok(Self {
			raw,
			step_size,
			abs_steps,
			steps,
			axis,
		})
	}

	pub fn raw(&self) -> &'a [u8] {
		self.raw
	}
	pub fn step_size(&self) -> usize {
		self.step_size
	}
	pub fn abs_steps(&self) -> i64 {
		self.abs_steps
	}
	pub fn steps(&self) -> i64 {
		self.steps
	}
	pub fn axis(&self) -> Option<TimeAxis> {
		self.axis
	}

	//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
	// [関数]	DataView::check_channel
	// [機能]	チャンネルの値が1ステップに収まり、遅れの補正をしてもデータの中を指すことを確かめる
	// [引数]	ch	: チャンネル
	// [戻値]	合わなければ BadChannel
	// [備考]	読み込んだTMDでは必ず成り立つ。負の遅れは、補正後に負になる位置を最後のステップに丸めるので制限しない
	//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
	pub fn check_channel(&self, ch: &Channel) -> Result<(), DataError> {
		let size = ch.data_type.size();
		let fits = ch.offset.checked_add(size).is_some_and(|end| end <= self.step_size);
		let bit_ok = !ch.data_type.is_bit() || (ch.bit as usize) < size * 8;
		let delay_ok = ch.delay > i64::from(i32::MIN) - 1 && ch.delay <= self.abs_steps - self.steps;
		if fits && bit_ok && delay_ok {
			Ok(())
		} else {
			Err(DataError::BadChannel)
		}
	}

	//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
	// [関数]	DataView::step_index
	// [機能]	表示位置で読むステップの番号を求める
	// [引数]	ch		: チャンネル
	//			pos		: 表示位置。範囲外でもよい
	//			correct	: true:遅れの補正をする
	// [戻値]	ステップの番号。abs_steps が 0 なら負
	// [備考]	位置の丸め方は CHsDataMF::GetStepTop と同じ
	//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
	pub(crate) fn step_index(&self, ch: &Channel, pos: i64, correct: bool) -> i64 {
		step_index(self.abs_steps, self.steps, ch.delay, pos, correct)
	}

	//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
	// [関数]	DataView::value
	// [機能]	1点の工学値を読む
	// [引数]	ch		: チャンネル。check_channel で確かめたもの
	//			pos		: 表示位置。範囲外の扱いは step_index と同じ
	//			correct	: true:遅れの補正をする
	// [戻値]	工学値。有効範囲の外か、データがなければ None
	// [備考]	なし
	//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
	pub fn value(&self, ch: &Channel, pos: i64, correct: bool) -> Option<f64> {
		let mut result = None;
		// 端の位置でも足し算があふれないようにする。範囲外の丸め方は変わらない
		let pos = pos.clamp(i64::MIN / 2, i64::MAX / 2);
		self.for_each_value(ch, pos, 1, correct, |value| result = Some(value));
		result
	}

	//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
	// [関数]	DataView::for_each_value
	// [機能]	続いた位置の工学値を順に読み、有効なものだけを渡す
	// [引数]	ch		: チャンネル。check_channel で確かめたもの
	//			pos		: 最初の表示位置。範囲外の扱いは step_index と同じ
	//			count	: 点数。pos + count が i64 に収まること
	//			correct	: true:遅れの補正をする
	//			f		: 値を受け取る関数
	// [戻値]	なし
	// [備考]	型ごとに展開される
	//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
	pub fn for_each_value(&self, ch: &Channel, pos: i64, count: i64, correct: bool, f: impl FnMut(f64)) {
		self.for_each::<true>(ch, pos, count, correct, f);
	}

	// 続いた位置の工学値を順に読み、有効範囲の外の値も渡す。引数は for_each_value と同じ
	pub fn for_each_any_value(&self, ch: &Channel, pos: i64, count: i64, correct: bool, f: impl FnMut(f64)) {
		self.for_each::<false>(ch, pos, count, correct, f);
	}

	// 表示位置の範囲のうち、丸めのない区間 [mid, tail) と、位置に足すとステップの番号になる数を返す
	#[inline(always)]
	fn plain_range(&self, ch: &Channel, (pos, end): (i64, i64), correct: bool) -> (i64, i64, i64) {
		let (shift, last) = if correct {
			(ch.delay, self.abs_steps.min(self.steps + ch.delay.max(0)))
		} else {
			(0, self.abs_steps)
		};
		let mid = (-shift).max(0).clamp(pos, end);
		(mid, (last - shift).clamp(mid, end), shift)
	}

	// 続いた位置の工学値を out に入れる。有効範囲は調べない。データがなければ 0
	pub(crate) fn read(&self, ch: &Channel, pos: i64, correct: bool, out: &mut [f64]) {
		struct ReadRows<'a>(&'a [u8], usize, &'a mut [f64]);
		impl ReaderVisitor for ReadRows<'_> {
			type Output = ();
			#[inline(always)]
			fn visit<R: Fn(&[u8]) -> f64>(self, size: usize, read: R) {
				for (p, v) in self.0.chunks(self.1).zip(self.2) {
					*v = read(&p[..size]);
				}
			}
		}
		// 全部が丸めのない区間なら、続けて読む
		let count = out.len() as i64;
		let (mid, tail, shift) = self.plain_range(ch, (pos, pos + count), correct);
		if self.axis.is_none() && mid == pos && tail == pos + count && count > 0 {
			let top = (pos + shift) as usize * self.step_size + ch.offset;
			let end = top + (count - 1) as usize * self.step_size + ch.data_type.size();
			ch.with_reader(ReadRows(&self.raw[top..end], self.step_size, out));
			return;
		}
		out.fill(0.0);
		let mut rest = out.iter_mut();
		self.for_each_any_value(ch, pos, count, correct, |value| {
			if let Some(v) = rest.next() {
				*v = value;
			}
		});
	}

	//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
	// [関数]	DataView::for_each_row
	// [機能]	続いた行の工学値を順に渡す。有効範囲は調べない
	// [引数]	ch		: チャンネル。check_channel で確かめたもの
	//			rows	: 行の範囲(最初、最後の次)。表の中であること
	//			f		: 値を受け取る関数
	// [戻値]	なし
	// [備考]	時間軸や遅れは見ない。型ごとに展開される
	//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
	pub(crate) fn for_each_row(&self, ch: &Channel, rows: (i64, i64), f: impl FnMut(f64)) {
		struct Rows<'a, F>(&'a DataView<'a>, usize, (i64, i64), F);
		impl<F: FnMut(f64)> ReaderVisitor for Rows<'_, F> {
			type Output = ();
			#[inline(always)]
			fn visit<R: Fn(&[u8]) -> f64>(mut self, size: usize, read: R) {
				let (from, to) = self.2;
				if from < to {
					let top = from as usize * self.0.step_size + self.1;
					let end = top + (to - from - 1) as usize * self.0.step_size + size;
					for p in self.0.raw[top..end].chunks(self.0.step_size) {
						(self.3)(read(p));
					}
				}
			}
		}
		ch.with_reader(Rows(self, ch.offset, rows, f));
	}

	// 番号で指定した行の工学値を out に入れる。番号は行の数未満であること
	pub(crate) fn read_steps(&self, ch: &Channel, steps: &[usize], out: &mut [f64]) {
		struct ReadSteps<'a>(&'a DataView<'a>, usize, &'a [usize], &'a mut [f64]);
		impl ReaderVisitor for ReadSteps<'_> {
			type Output = ();
			#[inline(always)]
			fn visit<R: Fn(&[u8]) -> f64>(self, size: usize, read: R) {
				for (&step, v) in self.2.iter().zip(self.3) {
					*v = read(&self.0.raw[step * self.0.step_size + self.1..][..size]);
				}
			}
		}
		ch.with_reader(ReadSteps(self, ch.offset, steps, out));
	}

	// VALID_ONLY が true なら、有効範囲の中の値だけを渡す
	#[inline(always)]
	fn for_each<const VALID_ONLY: bool>(&self, ch: &Channel, pos: i64, count: i64, correct: bool, f: impl FnMut(f64)) {
		if self.abs_steps > 0 && count > 0 {
			ch.with_reader(ForEachValue::<_, VALID_ONLY> {
				data: self,
				ch,
				pos,
				end: pos + count,
				correct,
				f,
			});
		}
	}
}

//---------------------------------------------------------------------------------------------------------------------
//	目的:	for_each_value と for_each_any_value の処理。丸めのない区間は続けて読み、その前後は1点ずつ位置を求める
//---------------------------------------------------------------------------------------------------------------------
struct ForEachValue<'a, F, const VALID_ONLY: bool> {
	data: &'a DataView<'a>, // 対象のデータ
	ch: &'a Channel,        // チャンネル
	pos: i64,               // 最初の表示位置
	end: i64,               // 最後の次の表示位置
	correct: bool,          // true:遅れの補正をする
	f: F,                   // 値を受け取る関数
}

impl<F: FnMut(f64), const VALID_ONLY: bool> ReaderVisitor for ForEachValue<'_, F, VALID_ONLY> {
	type Output = ();

	#[inline(always)]
	fn visit<R: Fn(&[u8]) -> f64>(mut self, size: usize, read: R) {
		let (data, ch) = (self.data, self.ch);
		let (lo, hi) = (ch.min_limit, ch.max_limit);
		let mut emit = |p: &[u8]| {
			let value = read(p);
			if !VALID_ONLY || (value > lo && value < hi) {
				(self.f)(value);
			}
		};
		// 時間軸のある表では、ステップの番号を行にする。同じ行が続く間は、読んだ値を使う--------------
		if let Some(axis) = data.axis {
			let (mut from, mut to, mut row) = (0, i64::MIN, 0);
			for pos in self.pos..self.end {
				let step = data.step_index(ch, pos, self.correct);
				if step < from || step >= to {
					row = if step == to && row + 1 < axis.rows() {
						row + 1
					} else {
						axis.row_at(step)
					};
					from = axis.row_start(row);
					to = axis.row_start(row + 1);
					// 表の端の外では、その1点だけに使う
					if step < from || step >= to {
						row = axis.row_at(step);
						(from, to) = (step, step + 1);
					}
				}
				emit(&data.raw[row as usize * data.step_size + ch.offset..]);
			}
			return;
		}
		let (mid, tail, shift) = data.plain_range(ch, (self.pos, self.end), self.correct);
		let edge = |pos| data.step_index(ch, pos, self.correct) as usize * data.step_size + ch.offset;
		for pos in self.pos..mid {
			emit(&data.raw[edge(pos)..]);
		}
		if mid < tail {
			let top = (mid + shift) as usize * data.step_size + ch.offset;
			let end = top + (tail - mid - 1) as usize * data.step_size + size;
			for p in data.raw[top..end].chunks(data.step_size) {
				emit(p);
			}
		}
		for pos in tail..self.end {
			emit(&data.raw[edge(pos)..]);
		}
	}
}
