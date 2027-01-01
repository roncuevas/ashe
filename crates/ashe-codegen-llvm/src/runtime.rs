pub(super) const CHAR_PRINT_RUNTIME: &str = "define internal void @ashe_print_char(i32 %scalar) {\nentry:\n  %one = icmp ule i32 %scalar, 127\n  br i1 %one, label %onebyte, label %check.two\nonebyte:\n  call i32 @putchar(i32 %scalar)\n  br label %done\ncheck.two:\n  %two = icmp ule i32 %scalar, 2047\n  br i1 %two, label %twobyte, label %check.three\ntwobyte:\n  %two.high = lshr i32 %scalar, 6\n  %two.first = or i32 %two.high, 192\n  call i32 @putchar(i32 %two.first)\n  %two.low = and i32 %scalar, 63\n  %two.second = or i32 %two.low, 128\n  call i32 @putchar(i32 %two.second)\n  br label %done\ncheck.three:\n  %three = icmp ule i32 %scalar, 65535\n  br i1 %three, label %threebyte, label %fourbyte\nthreebyte:\n  %three.high = lshr i32 %scalar, 12\n  %three.first = or i32 %three.high, 224\n  call i32 @putchar(i32 %three.first)\n  %three.mid.raw = lshr i32 %scalar, 6\n  %three.mid = and i32 %three.mid.raw, 63\n  %three.second = or i32 %three.mid, 128\n  call i32 @putchar(i32 %three.second)\n  %three.low = and i32 %scalar, 63\n  %three.third = or i32 %three.low, 128\n  call i32 @putchar(i32 %three.third)\n  br label %done\nfourbyte:\n  %four.high = lshr i32 %scalar, 18\n  %four.first = or i32 %four.high, 240\n  call i32 @putchar(i32 %four.first)\n  %four.high.mid.raw = lshr i32 %scalar, 12\n  %four.high.mid = and i32 %four.high.mid.raw, 63\n  %four.second = or i32 %four.high.mid, 128\n  call i32 @putchar(i32 %four.second)\n  %four.low.mid.raw = lshr i32 %scalar, 6\n  %four.low.mid = and i32 %four.low.mid.raw, 63\n  %four.third = or i32 %four.low.mid, 128\n  call i32 @putchar(i32 %four.third)\n  %four.low = and i32 %scalar, 63\n  %four.fourth = or i32 %four.low, 128\n  call i32 @putchar(i32 %four.fourth)\n  br label %done\ndone:\n  ret void\n}\n\n";

pub(super) const HEAP_ALLOCATION_RUNTIME: &str = r#"declare ptr @malloc(i64)
declare void @free(ptr)
declare ptr @memcpy(ptr, ptr, i64)
declare void @abort() noreturn
declare i32 @asprintf(ptr, ptr, ...)
define internal void @ashe_array_retain(ptr %data) {
entry:
  %header = getelementptr i8, ptr %data, i64 -16
  %references = load i64, ptr %header
  %invalid = icmp sle i64 %references, 0
  %overflow = icmp eq i64 %references, 9223372036854775807
  %failed.count = or i1 %invalid, %overflow
  br i1 %failed.count, label %failed, label %retain
failed:
  call void @abort()
  unreachable
retain:
  %updated = add i64 %references, 1
  store i64 %updated, ptr %header
  ret void
}

define internal void @ashe_array_release(ptr %data, i64 %length, i64 %stride, ptr %drop_element) {
entry:
  %header = getelementptr i8, ptr %data, i64 -16
  %references = load i64, ptr %header
  %invalid = icmp sle i64 %references, 0
  br i1 %invalid, label %failed, label %decrement
failed:
  call void @abort()
  unreachable
decrement:
  %updated = sub i64 %references, 1
  store i64 %updated, ptr %header
  %last = icmp eq i64 %updated, 0
  br i1 %last, label %destroy, label %done
destroy:
  ;@ASHE_UNTRACK_ARRAY_HEADER@
  %has_dropper = icmp ne ptr %drop_element, null
  br i1 %has_dropper, label %loop, label %free
loop:
  %index = phi i64 [ 0, %destroy ], [ %next_index, %drop ]
  %finished = icmp uge i64 %index, %length
  br i1 %finished, label %free, label %drop
drop:
  %offset = mul i64 %index, %stride
  %element = getelementptr i8, ptr %data, i64 %offset
  call void %drop_element(ptr %element)
  %next_index = add i64 %index, 1
  br label %loop
free:
  call void @free(ptr %header)
  br label %done
done:
  ret void
}

"#;

pub(super) const ALLOCATION_TRACKING_RUNTIME: &str = r#"@.ashe.allocations = internal global ptr null

define internal void @ashe_track_allocation(ptr %memory) {
entry:
  %node = call ptr @malloc(i64 16)
  %failed = icmp eq ptr %node, null
  br i1 %failed, label %allocation.failed, label %record
allocation.failed:
  call void @free(ptr %memory)
  call void @abort()
  unreachable
record:
  %allocation.slot = getelementptr { ptr, ptr }, ptr %node, i32 0, i32 0
  store ptr %memory, ptr %allocation.slot
  %next.slot = getelementptr { ptr, ptr }, ptr %node, i32 0, i32 1
  %old.head = load ptr, ptr @.ashe.allocations
  store ptr %old.head, ptr %next.slot
  store ptr %node, ptr @.ashe.allocations
  ret void
}

define internal void @ashe_cleanup_allocations() {
entry:
  %head = load ptr, ptr @.ashe.allocations
  br label %loop
loop:
  %node = phi ptr [ %head, %entry ], [ %next, %release ]
  %finished = icmp eq ptr %node, null
  br i1 %finished, label %done, label %release
release:
  %allocation.slot = getelementptr { ptr, ptr }, ptr %node, i32 0, i32 0
  %allocation = load ptr, ptr %allocation.slot
  %next.slot = getelementptr { ptr, ptr }, ptr %node, i32 0, i32 1
  %next = load ptr, ptr %next.slot
  call void @free(ptr %allocation)
  call void @free(ptr %node)
  br label %loop
done:
  ret void
}

define internal void @ashe_untrack_allocation(ptr %memory) {
entry:
  br label %loop
loop:
  %previous.slot = phi ptr [ @.ashe.allocations, %entry ], [ %advance.next.slot, %advance ]
  %node = load ptr, ptr %previous.slot
  %finished = icmp eq ptr %node, null
  br i1 %finished, label %done, label %check
check:
  %allocation.slot = getelementptr { ptr, ptr }, ptr %node, i32 0, i32 0
  %allocation = load ptr, ptr %allocation.slot
  %matches = icmp eq ptr %allocation, %memory
  br i1 %matches, label %remove, label %advance
remove:
  %remove.next.slot = getelementptr { ptr, ptr }, ptr %node, i32 0, i32 1
  %remove.next = load ptr, ptr %remove.next.slot
  store ptr %remove.next, ptr %previous.slot
  call void @free(ptr %node)
  br label %done
advance:
  %advance.next.slot = getelementptr { ptr, ptr }, ptr %node, i32 0, i32 1
  br label %loop
done:
  ret void
}

"#;

pub(super) const STRING_RUNTIME: &str = r#"define internal i64 @ashe_string_length(ptr %string) {
entry:
  %length.slot = getelementptr { i64, ptr, i64 }, ptr %string, i32 0, i32 0
  %length = load i64, ptr %length.slot
  ret i64 %length
}

define internal ptr @ashe_string_data(ptr %string) {
entry:
  %data.slot = getelementptr { i64, ptr, i64 }, ptr %string, i32 0, i32 1
  %data = load ptr, ptr %data.slot
  ret ptr %data
}

define internal i32 @ashe_write_string(ptr %string, ptr %stream) {
entry:
  %length = call i64 @ashe_string_length(ptr %string)
  %data = call ptr @ashe_string_data(ptr %string)
  %written = call i64 @fwrite(ptr %data, i64 1, i64 %length, ptr %stream)
  %complete = icmp eq i64 %written, %length
  %status = select i1 %complete, i32 0, i32 -1
  ret i32 %status
}

define internal void @ashe_print_string(ptr %string) {
entry:
  %length = call i64 @ashe_string_length(ptr %string)
  %data = call ptr @ashe_string_data(ptr %string)
  br label %loop
loop:
  %index = phi i64 [ 0, %entry ], [ %next, %body ]
  %finished = icmp uge i64 %index, %length
  br i1 %finished, label %done, label %body
body:
  %byte.pointer = getelementptr i8, ptr %data, i64 %index
  %byte = load i8, ptr %byte.pointer
  %character = zext i8 %byte to i32
  %ignored = call i32 @putchar(i32 %character)
  %next = add i64 %index, 1
  br label %loop
done:
  ret void
}

define internal void @ashe_string_retain(ptr %string) {
entry:
  %references.slot = getelementptr { i64, ptr, i64 }, ptr %string, i32 0, i32 2
  %references = load i64, ptr %references.slot
  %static = icmp eq i64 %references, -1
  br i1 %static, label %done, label %check
check:
  %invalid = icmp sle i64 %references, 0
  %overflow = icmp eq i64 %references, 9223372036854775807
  %failed = or i1 %invalid, %overflow
  br i1 %failed, label %allocation.failed, label %retain
allocation.failed:
  call void @abort()
  unreachable
retain:
  %updated = add i64 %references, 1
  store i64 %updated, ptr %references.slot
  br label %done
done:
  ret void
}

define internal void @ashe_string_release(ptr %string) {
entry:
  %references.slot = getelementptr { i64, ptr, i64 }, ptr %string, i32 0, i32 2
  %references = load i64, ptr %references.slot
  %static = icmp eq i64 %references, -1
  br i1 %static, label %done, label %check
check:
  %invalid = icmp sle i64 %references, 0
  br i1 %invalid, label %allocation.failed, label %decrement
allocation.failed:
  call void @abort()
  unreachable
decrement:
  %updated = sub i64 %references, 1
  store i64 %updated, ptr %references.slot
  %last = icmp eq i64 %updated, 0
  br i1 %last, label %destroy, label %done
destroy:
  %data = call ptr @ashe_string_data(ptr %string)
  ;@ASHE_UNTRACK_STRING_DATA@
  call void @free(ptr %data)
  ;@ASHE_UNTRACK_STRING_DESCRIPTOR@
  call void @free(ptr %string)
  br label %done
done:
  ret void
}

define internal ptr @ashe_make_string(ptr %data, i64 %length) {
entry:
  %descriptor = call ptr @malloc(i64 24)
  %failed = icmp eq ptr %descriptor, null
  br i1 %failed, label %allocation.failed, label %record
allocation.failed:
  call void @free(ptr %data)
  call void @abort()
  unreachable
record:
  %length.slot = getelementptr { i64, ptr, i64 }, ptr %descriptor, i32 0, i32 0
  store i64 %length, ptr %length.slot
  %data.slot = getelementptr { i64, ptr, i64 }, ptr %descriptor, i32 0, i32 1
  store ptr %data, ptr %data.slot
  %references.slot = getelementptr { i64, ptr, i64 }, ptr %descriptor, i32 0, i32 2
  store i64 1, ptr %references.slot
  ;@ASHE_TRACK_STRING_DATA@
  ;@ASHE_TRACK_STRING_DESCRIPTOR@
  ret ptr %descriptor
}

define internal ptr @ashe_wrap_c_string(ptr %data) {
entry:
  %length = call i64 @strlen(ptr %data)
  %allocation_size = add i64 %length, 1
  %copy = call ptr @malloc(i64 %allocation_size)
  %failed = icmp eq ptr %copy, null
  br i1 %failed, label %allocation.failed, label %copy.data
allocation.failed:
  call void @abort()
  unreachable
copy.data:
  call ptr @memcpy(ptr %copy, ptr %data, i64 %allocation_size)
  %descriptor = call ptr @ashe_make_string(ptr %copy, i64 %length)
  ret ptr %descriptor
}

"#;

pub(super) const CHAR_STRING_RUNTIME: &str = r#"define internal ptr @ashe_char_string(i32 %scalar) {
entry:
  %buffer = call ptr @malloc(i64 5)
  %failed = icmp eq ptr %buffer, null
  br i1 %failed, label %allocation.failed, label %check.one
allocation.failed:
  call void @abort()
  unreachable
check.one:
  %one = icmp ule i32 %scalar, 127
  br i1 %one, label %onebyte, label %check.two
onebyte:
  %one.byte = trunc i32 %scalar to i8
  %one.slot = getelementptr i8, ptr %buffer, i64 0
  store i8 %one.byte, ptr %one.slot
  %one.end = getelementptr i8, ptr %buffer, i64 1
  store i8 0, ptr %one.end
  br label %done
check.two:
  %two = icmp ule i32 %scalar, 2047
  br i1 %two, label %twobyte, label %check.three
twobyte:
  %two.high = lshr i32 %scalar, 6
  %two.first = or i32 %two.high, 192
  %two.first.byte = trunc i32 %two.first to i8
  %two.first.slot = getelementptr i8, ptr %buffer, i64 0
  store i8 %two.first.byte, ptr %two.first.slot
  %two.low = and i32 %scalar, 63
  %two.second = or i32 %two.low, 128
  %two.second.byte = trunc i32 %two.second to i8
  %two.second.slot = getelementptr i8, ptr %buffer, i64 1
  store i8 %two.second.byte, ptr %two.second.slot
  %two.end = getelementptr i8, ptr %buffer, i64 2
  store i8 0, ptr %two.end
  br label %done
check.three:
  %three = icmp ule i32 %scalar, 65535
  br i1 %three, label %threebyte, label %fourbyte
threebyte:
  %three.high = lshr i32 %scalar, 12
  %three.first = or i32 %three.high, 224
  %three.first.byte = trunc i32 %three.first to i8
  %three.first.slot = getelementptr i8, ptr %buffer, i64 0
  store i8 %three.first.byte, ptr %three.first.slot
  %three.mid.raw = lshr i32 %scalar, 6
  %three.mid = and i32 %three.mid.raw, 63
  %three.second = or i32 %three.mid, 128
  %three.second.byte = trunc i32 %three.second to i8
  %three.second.slot = getelementptr i8, ptr %buffer, i64 1
  store i8 %three.second.byte, ptr %three.second.slot
  %three.low = and i32 %scalar, 63
  %three.third = or i32 %three.low, 128
  %three.third.byte = trunc i32 %three.third to i8
  %three.third.slot = getelementptr i8, ptr %buffer, i64 2
  store i8 %three.third.byte, ptr %three.third.slot
  %three.end = getelementptr i8, ptr %buffer, i64 3
  store i8 0, ptr %three.end
  br label %done
fourbyte:
  %four.high = lshr i32 %scalar, 18
  %four.first = or i32 %four.high, 240
  %four.first.byte = trunc i32 %four.first to i8
  %four.first.slot = getelementptr i8, ptr %buffer, i64 0
  store i8 %four.first.byte, ptr %four.first.slot
  %four.high.mid.raw = lshr i32 %scalar, 12
  %four.high.mid = and i32 %four.high.mid.raw, 63
  %four.second = or i32 %four.high.mid, 128
  %four.second.byte = trunc i32 %four.second to i8
  %four.second.slot = getelementptr i8, ptr %buffer, i64 1
  store i8 %four.second.byte, ptr %four.second.slot
  %four.low.mid.raw = lshr i32 %scalar, 6
  %four.low.mid = and i32 %four.low.mid.raw, 63
  %four.third = or i32 %four.low.mid, 128
  %four.third.byte = trunc i32 %four.third to i8
  %four.third.slot = getelementptr i8, ptr %buffer, i64 2
  store i8 %four.third.byte, ptr %four.third.slot
  %four.low = and i32 %scalar, 63
  %four.fourth = or i32 %four.low, 128
  %four.fourth.byte = trunc i32 %four.fourth to i8
  %four.fourth.slot = getelementptr i8, ptr %buffer, i64 3
  store i8 %four.fourth.byte, ptr %four.fourth.slot
  %four.end = getelementptr i8, ptr %buffer, i64 4
  store i8 0, ptr %four.end
  br label %done
done:
  %length = phi i64 [ 1, %onebyte ], [ 2, %twobyte ], [ 3, %threebyte ], [ 4, %fourbyte ]
  %string = call ptr @ashe_make_string(ptr %buffer, i64 %length)
  ret ptr %string
}
"#;

pub(super) const STRING_ITERATION_RUNTIME: &str = r#"define internal i32 @ashe_utf8_next(ptr %data, ptr %cursor) {
entry:
  %offset = load i64, ptr %cursor
  %first.ptr = getelementptr i8, ptr %data, i64 %offset
  %first.byte = load i8, ptr %first.ptr
  %first = zext i8 %first.byte to i32
  %ascii = icmp ult i32 %first, 128
  br i1 %ascii, label %ascii.value, label %multibyte
ascii.value:
  %ascii.next = add i64 %offset, 1
  store i64 %ascii.next, ptr %cursor
  ret i32 %first
multibyte:
  %two.byte = icmp ult i32 %first, 224
  br i1 %two.byte, label %decode.two, label %three.or.four
decode.two:
  %two.next.offset = add i64 %offset, 1
  %two.next.ptr = getelementptr i8, ptr %data, i64 %two.next.offset
  %two.byte.raw = load i8, ptr %two.next.ptr
  %two.byte.value = zext i8 %two.byte.raw to i32
  %two.head = and i32 %first, 31
  %two.head.shifted = shl i32 %two.head, 6
  %two.tail = and i32 %two.byte.value, 63
  %two.scalar = or i32 %two.head.shifted, %two.tail
  %two.end = add i64 %offset, 2
  store i64 %two.end, ptr %cursor
  ret i32 %two.scalar
three.or.four:
  %three.byte = icmp ult i32 %first, 240
  br i1 %three.byte, label %decode.three, label %decode.four
decode.three:
  %three.next.offset = add i64 %offset, 1
  %three.next.ptr = getelementptr i8, ptr %data, i64 %three.next.offset
  %three.byte.raw = load i8, ptr %three.next.ptr
  %three.byte.value = zext i8 %three.byte.raw to i32
  %three.last.offset = add i64 %offset, 2
  %three.last.ptr = getelementptr i8, ptr %data, i64 %three.last.offset
  %three.last.raw = load i8, ptr %three.last.ptr
  %three.last.value = zext i8 %three.last.raw to i32
  %three.head = and i32 %first, 15
  %three.head.shifted = shl i32 %three.head, 12
  %three.middle = and i32 %three.byte.value, 63
  %three.middle.shifted = shl i32 %three.middle, 6
  %three.tail = and i32 %three.last.value, 63
  %three.parts = or i32 %three.head.shifted, %three.middle.shifted
  %three.scalar = or i32 %three.parts, %three.tail
  %three.end = add i64 %offset, 3
  store i64 %three.end, ptr %cursor
  ret i32 %three.scalar
decode.four:
  %four.next.offset = add i64 %offset, 1
  %four.next.ptr = getelementptr i8, ptr %data, i64 %four.next.offset
  %four.byte.raw = load i8, ptr %four.next.ptr
  %four.byte.value = zext i8 %four.byte.raw to i32
  %four.middle.offset = add i64 %offset, 2
  %four.middle.ptr = getelementptr i8, ptr %data, i64 %four.middle.offset
  %four.middle.raw = load i8, ptr %four.middle.ptr
  %four.middle.value = zext i8 %four.middle.raw to i32
  %four.last.offset = add i64 %offset, 3
  %four.last.ptr = getelementptr i8, ptr %data, i64 %four.last.offset
  %four.last.raw = load i8, ptr %four.last.ptr
  %four.last.value = zext i8 %four.last.raw to i32
  %four.head = and i32 %first, 7
  %four.head.shifted = shl i32 %four.head, 18
  %four.middle.head = and i32 %four.byte.value, 63
  %four.middle.head.shifted = shl i32 %four.middle.head, 12
  %four.middle.tail = and i32 %four.middle.value, 63
  %four.middle.tail.shifted = shl i32 %four.middle.tail, 6
  %four.tail = and i32 %four.last.value, 63
  %four.parts.a = or i32 %four.head.shifted, %four.middle.head.shifted
  %four.parts.b = or i32 %four.middle.tail.shifted, %four.tail
  %four.scalar = or i32 %four.parts.a, %four.parts.b
  %four.end = add i64 %offset, 4
  store i64 %four.end, ptr %cursor
  ret i32 %four.scalar
}

"#;

/// Destroys every element but the one at `%taken`, then releases the storage
/// with no elements left. An array holding futures has exactly one owner.
pub(super) const ARRAY_TAKE_RUNTIME: &str = r#"define internal void @ashe.array.take(ptr %data, i64 %length, i64 %stride, ptr %drop_element, i64 %taken) {
entry:
  %header = getelementptr i8, ptr %data, i64 -16
  %references = load i64, ptr %header
  %unique = icmp eq i64 %references, 1
  br i1 %unique, label %loop, label %failed
failed:
  call void @abort()
  unreachable
loop:
  %index = phi i64 [ 0, %entry ], [ %next_index, %step ]
  %finished = icmp uge i64 %index, %length
  br i1 %finished, label %release, label %check
check:
  %is_taken = icmp eq i64 %index, %taken
  br i1 %is_taken, label %step, label %drop
drop:
  %offset = mul i64 %index, %stride
  %element = getelementptr i8, ptr %data, i64 %offset
  call void %drop_element(ptr %element)
  br label %step
step:
  %next_index = add i64 %index, 1
  br label %loop
release:
  call void @ashe_array_release(ptr %data, i64 0, i64 %stride, ptr %drop_element)
  ret void
}
"#;
