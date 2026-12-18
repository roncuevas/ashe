//! Runtime UTF-8 validation needed by generated length-delimited String exports.

pub(super) const UTF8_VALIDATOR_RUNTIME: &str = r#"define internal i1 @__ashe_ffi_utf8_validate(ptr %data, i64 %length) {
entry:
  %negative.length = icmp slt i64 %length, 0
  br i1 %negative.length, label %invalid, label %loop
loop:
  %index = phi i64 [ 0, %entry ], [ %next.index, %next.one ], [ %next.two, %next.two.valid ], [ %next.three, %next.three.valid ], [ %next.four, %next.four.valid ]
  %finished = icmp eq i64 %index, %length
  br i1 %finished, label %valid, label %classify
classify:
  %first.pointer = getelementptr i8, ptr %data, i64 %index
  %first.byte = load i8, ptr %first.pointer
  %first = zext i8 %first.byte to i32
  %ascii = icmp ule i32 %first, 127
  br i1 %ascii, label %next.one, label %classify.two
next.one:
  %next.index = add i64 %index, 1
  br label %loop
classify.two:
  %two.lower = icmp uge i32 %first, 194
  %two.upper = icmp ule i32 %first, 223
  %is.two = and i1 %two.lower, %two.upper
  br i1 %is.two, label %decode.two, label %classify.three
decode.two:
  %remaining.two = sub i64 %length, %index
  %enough.two = icmp uge i64 %remaining.two, 2
  br i1 %enough.two, label %check.two, label %invalid
check.two:
  %second.offset = add i64 %index, 1
  %second.pointer = getelementptr i8, ptr %data, i64 %second.offset
  %second.byte = load i8, ptr %second.pointer
  %second = zext i8 %second.byte to i32
  %second.low = icmp uge i32 %second, 128
  %second.high = icmp ule i32 %second, 191
  %second.valid = and i1 %second.low, %second.high
  br i1 %second.valid, label %next.two.valid, label %invalid
next.two.valid:
  %next.two = add i64 %index, 2
  br label %loop
classify.three:
  %three.lower = icmp uge i32 %first, 224
  %three.upper = icmp ule i32 %first, 239
  %is.three = and i1 %three.lower, %three.upper
  br i1 %is.three, label %decode.three, label %classify.four
decode.three:
  %remaining.three = sub i64 %length, %index
  %enough.three = icmp uge i64 %remaining.three, 3
  br i1 %enough.three, label %check.three.first, label %invalid
check.three.first:
  %three.second.offset = add i64 %index, 1
  %three.second.pointer = getelementptr i8, ptr %data, i64 %three.second.offset
  %three.second.byte = load i8, ptr %three.second.pointer
  %three.second = zext i8 %three.second.byte to i32
  %three.second.low = icmp uge i32 %three.second, 128
  %three.second.high = icmp ule i32 %three.second, 191
  %is.e0 = icmp eq i32 %first, 224
  %is.ed = icmp eq i32 %first, 237
  %e0.minimum = icmp uge i32 %three.second, 160
  %ed.maximum = icmp ule i32 %three.second, 159
  %not.e0 = xor i1 %is.e0, true
  %not.ed = xor i1 %is.ed, true
  %e0.valid = or i1 %not.e0, %e0.minimum
  %ed.valid = or i1 %not.ed, %ed.maximum
  %three.low.valid = and i1 %three.second.low, %three.second.high
  %three.range.valid = and i1 %e0.valid, %ed.valid
  %three.second.valid = and i1 %three.low.valid, %three.range.valid
  br i1 %three.second.valid, label %check.three.last, label %invalid
check.three.last:
  %three.last.offset = add i64 %index, 2
  %three.last.pointer = getelementptr i8, ptr %data, i64 %three.last.offset
  %three.last.byte = load i8, ptr %three.last.pointer
  %three.last = zext i8 %three.last.byte to i32
  %three.last.low = icmp uge i32 %three.last, 128
  %three.last.high = icmp ule i32 %three.last, 191
  %three.last.valid = and i1 %three.last.low, %three.last.high
  br i1 %three.last.valid, label %next.three.valid, label %invalid
next.three.valid:
  %next.three = add i64 %index, 3
  br label %loop
classify.four:
  %four.lower = icmp uge i32 %first, 240
  %four.upper = icmp ule i32 %first, 244
  %is.four = and i1 %four.lower, %four.upper
  br i1 %is.four, label %decode.four, label %invalid
decode.four:
  %remaining.four = sub i64 %length, %index
  %enough.four = icmp uge i64 %remaining.four, 4
  br i1 %enough.four, label %check.four.first, label %invalid
check.four.first:
  %four.second.offset = add i64 %index, 1
  %four.second.pointer = getelementptr i8, ptr %data, i64 %four.second.offset
  %four.second.byte = load i8, ptr %four.second.pointer
  %four.second = zext i8 %four.second.byte to i32
  %four.second.low = icmp uge i32 %four.second, 128
  %four.second.high = icmp ule i32 %four.second, 191
  %is.f0 = icmp eq i32 %first, 240
  %is.f4 = icmp eq i32 %first, 244
  %f0.minimum = icmp uge i32 %four.second, 144
  %f4.maximum = icmp ule i32 %four.second, 143
  %not.f0 = xor i1 %is.f0, true
  %not.f4 = xor i1 %is.f4, true
  %f0.valid = or i1 %not.f0, %f0.minimum
  %f4.valid = or i1 %not.f4, %f4.maximum
  %four.low.valid = and i1 %four.second.low, %four.second.high
  %four.range.valid = and i1 %f0.valid, %f4.valid
  %four.second.valid = and i1 %four.low.valid, %four.range.valid
  br i1 %four.second.valid, label %check.four.rest, label %invalid
check.four.rest:
  %four.third.offset = add i64 %index, 2
  %four.third.pointer = getelementptr i8, ptr %data, i64 %four.third.offset
  %four.third.byte = load i8, ptr %four.third.pointer
  %four.third = zext i8 %four.third.byte to i32
  %four.third.low = icmp uge i32 %four.third, 128
  %four.third.high = icmp ule i32 %four.third, 191
  %four.third.valid = and i1 %four.third.low, %four.third.high
  br i1 %four.third.valid, label %check.four.last, label %invalid
check.four.last:
  %four.last.offset = add i64 %index, 3
  %four.last.pointer = getelementptr i8, ptr %data, i64 %four.last.offset
  %four.last.byte = load i8, ptr %four.last.pointer
  %four.last = zext i8 %four.last.byte to i32
  %four.last.low = icmp uge i32 %four.last, 128
  %four.last.high = icmp ule i32 %four.last, 191
  %four.last.valid = and i1 %four.last.low, %four.last.high
  br i1 %four.last.valid, label %next.four.valid, label %invalid
next.four.valid:
  %next.four = add i64 %index, 4
  br label %loop
invalid:
  ret i1 false
valid:
  ret i1 true
}

"#;
