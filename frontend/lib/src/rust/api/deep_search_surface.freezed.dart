// GENERATED CODE - DO NOT MODIFY BY HAND
// coverage:ignore-file
// ignore_for_file: type=lint
// ignore_for_file: unused_element, deprecated_member_use, deprecated_member_use_from_same_package, use_function_type_syntax_for_parameters, unnecessary_const, avoid_init_to_null, invalid_override_different_default_values_named, prefer_expression_function_bodies, annotate_overrides, invalid_annotation_target, unnecessary_question_mark

part of 'deep_search_surface.dart';

// **************************************************************************
// FreezedGenerator
// **************************************************************************

// dart format off
T _$identity<T>(T value) => value;
/// @nodoc
mixin _$DeepSearchEventDto {





@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is DeepSearchEventDto);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
  return 'DeepSearchEventDto()';
}


}

/// @nodoc
class $DeepSearchEventDtoCopyWith<$Res>  {
$DeepSearchEventDtoCopyWith(DeepSearchEventDto _, $Res Function(DeepSearchEventDto) __);
}


/// Adds pattern-matching-related methods to [DeepSearchEventDto].
extension DeepSearchEventDtoPatterns on DeepSearchEventDto {
/// A variant of `map` that fallback to returning `orElse`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeMap<TResult extends Object?>({TResult Function( DeepSearchEventDto_Progress value)?  progress,TResult Function( DeepSearchEventDto_Done value)?  done,TResult Function( DeepSearchEventDto_Failed value)?  failed,required TResult orElse(),}){
final _that = this;
switch (_that) {
case DeepSearchEventDto_Progress() when progress != null:
return progress(_that);case DeepSearchEventDto_Done() when done != null:
return done(_that);case DeepSearchEventDto_Failed() when failed != null:
return failed(_that);case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// Callbacks receives the raw object, upcasted.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case final Subclass2 value:
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult map<TResult extends Object?>({required TResult Function( DeepSearchEventDto_Progress value)  progress,required TResult Function( DeepSearchEventDto_Done value)  done,required TResult Function( DeepSearchEventDto_Failed value)  failed,}){
final _that = this;
switch (_that) {
case DeepSearchEventDto_Progress():
return progress(_that);case DeepSearchEventDto_Done():
return done(_that);case DeepSearchEventDto_Failed():
return failed(_that);}
}
/// A variant of `map` that fallback to returning `null`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? mapOrNull<TResult extends Object?>({TResult? Function( DeepSearchEventDto_Progress value)?  progress,TResult? Function( DeepSearchEventDto_Done value)?  done,TResult? Function( DeepSearchEventDto_Failed value)?  failed,}){
final _that = this;
switch (_that) {
case DeepSearchEventDto_Progress() when progress != null:
return progress(_that);case DeepSearchEventDto_Done() when done != null:
return done(_that);case DeepSearchEventDto_Failed() when failed != null:
return failed(_that);case _:
  return null;

}
}
/// A variant of `when` that fallback to an `orElse` callback.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeWhen<TResult extends Object?>({TResult Function( int pagesWalked,  BigInt objectsSeen,  List<SearchHitDto> newHits)?  progress,TResult Function( bool completed,  int pagesWalked,  BigInt objectsSeen,  bool hitsTruncated,  bool pageCapped)?  done,TResult Function( String message)?  failed,required TResult orElse(),}) {final _that = this;
switch (_that) {
case DeepSearchEventDto_Progress() when progress != null:
return progress(_that.pagesWalked,_that.objectsSeen,_that.newHits);case DeepSearchEventDto_Done() when done != null:
return done(_that.completed,_that.pagesWalked,_that.objectsSeen,_that.hitsTruncated,_that.pageCapped);case DeepSearchEventDto_Failed() when failed != null:
return failed(_that.message);case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// As opposed to `map`, this offers destructuring.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case Subclass2(:final field2):
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult when<TResult extends Object?>({required TResult Function( int pagesWalked,  BigInt objectsSeen,  List<SearchHitDto> newHits)  progress,required TResult Function( bool completed,  int pagesWalked,  BigInt objectsSeen,  bool hitsTruncated,  bool pageCapped)  done,required TResult Function( String message)  failed,}) {final _that = this;
switch (_that) {
case DeepSearchEventDto_Progress():
return progress(_that.pagesWalked,_that.objectsSeen,_that.newHits);case DeepSearchEventDto_Done():
return done(_that.completed,_that.pagesWalked,_that.objectsSeen,_that.hitsTruncated,_that.pageCapped);case DeepSearchEventDto_Failed():
return failed(_that.message);}
}
/// A variant of `when` that fallback to returning `null`
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? whenOrNull<TResult extends Object?>({TResult? Function( int pagesWalked,  BigInt objectsSeen,  List<SearchHitDto> newHits)?  progress,TResult? Function( bool completed,  int pagesWalked,  BigInt objectsSeen,  bool hitsTruncated,  bool pageCapped)?  done,TResult? Function( String message)?  failed,}) {final _that = this;
switch (_that) {
case DeepSearchEventDto_Progress() when progress != null:
return progress(_that.pagesWalked,_that.objectsSeen,_that.newHits);case DeepSearchEventDto_Done() when done != null:
return done(_that.completed,_that.pagesWalked,_that.objectsSeen,_that.hitsTruncated,_that.pageCapped);case DeepSearchEventDto_Failed() when failed != null:
return failed(_that.message);case _:
  return null;

}
}

}

/// @nodoc


class DeepSearchEventDto_Progress extends DeepSearchEventDto {
  const DeepSearchEventDto_Progress({required this.pagesWalked, required this.objectsSeen, required final  List<SearchHitDto> newHits}): _newHits = newHits,super._();
  

 final  int pagesWalked;
/// Cumulative objects seen — `u64` per the numbers law.
 final  BigInt objectsSeen;
/// ONLY this page's new hits — the UI counts by addition.
 final  List<SearchHitDto> _newHits;
/// ONLY this page's new hits — the UI counts by addition.
 List<SearchHitDto> get newHits {
  if (_newHits is EqualUnmodifiableListView) return _newHits;
  // ignore: implicit_dynamic_type
  return EqualUnmodifiableListView(_newHits);
}


/// Create a copy of DeepSearchEventDto
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$DeepSearchEventDto_ProgressCopyWith<DeepSearchEventDto_Progress> get copyWith => _$DeepSearchEventDto_ProgressCopyWithImpl<DeepSearchEventDto_Progress>(this, _$identity);



@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is DeepSearchEventDto_Progress&&(identical(other.pagesWalked, pagesWalked) || other.pagesWalked == pagesWalked)&&(identical(other.objectsSeen, objectsSeen) || other.objectsSeen == objectsSeen)&&const DeepCollectionEquality().equals(other._newHits, _newHits));
}


@override
int get hashCode => Object.hash(runtimeType,pagesWalked,objectsSeen,const DeepCollectionEquality().hash(_newHits));

@override
String toString() {
  return 'DeepSearchEventDto.progress(pagesWalked: $pagesWalked, objectsSeen: $objectsSeen, newHits: $newHits)';
}


}

/// @nodoc
abstract mixin class $DeepSearchEventDto_ProgressCopyWith<$Res> implements $DeepSearchEventDtoCopyWith<$Res> {
  factory $DeepSearchEventDto_ProgressCopyWith(DeepSearchEventDto_Progress value, $Res Function(DeepSearchEventDto_Progress) _then) = _$DeepSearchEventDto_ProgressCopyWithImpl;
@useResult
$Res call({
 int pagesWalked, BigInt objectsSeen, List<SearchHitDto> newHits
});




}
/// @nodoc
class _$DeepSearchEventDto_ProgressCopyWithImpl<$Res>
    implements $DeepSearchEventDto_ProgressCopyWith<$Res> {
  _$DeepSearchEventDto_ProgressCopyWithImpl(this._self, this._then);

  final DeepSearchEventDto_Progress _self;
  final $Res Function(DeepSearchEventDto_Progress) _then;

/// Create a copy of DeepSearchEventDto
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? pagesWalked = null,Object? objectsSeen = null,Object? newHits = null,}) {
  return _then(DeepSearchEventDto_Progress(
pagesWalked: null == pagesWalked ? _self.pagesWalked : pagesWalked // ignore: cast_nullable_to_non_nullable
as int,objectsSeen: null == objectsSeen ? _self.objectsSeen : objectsSeen // ignore: cast_nullable_to_non_nullable
as BigInt,newHits: null == newHits ? _self._newHits : newHits // ignore: cast_nullable_to_non_nullable
as List<SearchHitDto>,
  ));
}


}

/// @nodoc


class DeepSearchEventDto_Done extends DeepSearchEventDto {
  const DeepSearchEventDto_Done({required this.completed, required this.pagesWalked, required this.objectsSeen, required this.hitsTruncated, required this.pageCapped}): super._();
  

/// `true` = the walk finished (complete or cap-declared-truncated,
/// cache committed); `false` = the operator cancelled it — partial,
/// cache untouched.
 final  bool completed;
 final  int pagesWalked;
 final  BigInt objectsSeen;
 final  bool hitsTruncated;
/// The walker hit its page ceiling: everything seen is real and
/// the cache committed, but the bucket has keys past the ceiling —
/// declared, never silent.
 final  bool pageCapped;

/// Create a copy of DeepSearchEventDto
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$DeepSearchEventDto_DoneCopyWith<DeepSearchEventDto_Done> get copyWith => _$DeepSearchEventDto_DoneCopyWithImpl<DeepSearchEventDto_Done>(this, _$identity);



@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is DeepSearchEventDto_Done&&(identical(other.completed, completed) || other.completed == completed)&&(identical(other.pagesWalked, pagesWalked) || other.pagesWalked == pagesWalked)&&(identical(other.objectsSeen, objectsSeen) || other.objectsSeen == objectsSeen)&&(identical(other.hitsTruncated, hitsTruncated) || other.hitsTruncated == hitsTruncated)&&(identical(other.pageCapped, pageCapped) || other.pageCapped == pageCapped));
}


@override
int get hashCode => Object.hash(runtimeType,completed,pagesWalked,objectsSeen,hitsTruncated,pageCapped);

@override
String toString() {
  return 'DeepSearchEventDto.done(completed: $completed, pagesWalked: $pagesWalked, objectsSeen: $objectsSeen, hitsTruncated: $hitsTruncated, pageCapped: $pageCapped)';
}


}

/// @nodoc
abstract mixin class $DeepSearchEventDto_DoneCopyWith<$Res> implements $DeepSearchEventDtoCopyWith<$Res> {
  factory $DeepSearchEventDto_DoneCopyWith(DeepSearchEventDto_Done value, $Res Function(DeepSearchEventDto_Done) _then) = _$DeepSearchEventDto_DoneCopyWithImpl;
@useResult
$Res call({
 bool completed, int pagesWalked, BigInt objectsSeen, bool hitsTruncated, bool pageCapped
});




}
/// @nodoc
class _$DeepSearchEventDto_DoneCopyWithImpl<$Res>
    implements $DeepSearchEventDto_DoneCopyWith<$Res> {
  _$DeepSearchEventDto_DoneCopyWithImpl(this._self, this._then);

  final DeepSearchEventDto_Done _self;
  final $Res Function(DeepSearchEventDto_Done) _then;

/// Create a copy of DeepSearchEventDto
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? completed = null,Object? pagesWalked = null,Object? objectsSeen = null,Object? hitsTruncated = null,Object? pageCapped = null,}) {
  return _then(DeepSearchEventDto_Done(
completed: null == completed ? _self.completed : completed // ignore: cast_nullable_to_non_nullable
as bool,pagesWalked: null == pagesWalked ? _self.pagesWalked : pagesWalked // ignore: cast_nullable_to_non_nullable
as int,objectsSeen: null == objectsSeen ? _self.objectsSeen : objectsSeen // ignore: cast_nullable_to_non_nullable
as BigInt,hitsTruncated: null == hitsTruncated ? _self.hitsTruncated : hitsTruncated // ignore: cast_nullable_to_non_nullable
as bool,pageCapped: null == pageCapped ? _self.pageCapped : pageCapped // ignore: cast_nullable_to_non_nullable
as bool,
  ));
}


}

/// @nodoc


class DeepSearchEventDto_Failed extends DeepSearchEventDto {
  const DeepSearchEventDto_Failed({required this.message}): super._();
  

/// Rust-voiced; shown as-is.
 final  String message;

/// Create a copy of DeepSearchEventDto
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$DeepSearchEventDto_FailedCopyWith<DeepSearchEventDto_Failed> get copyWith => _$DeepSearchEventDto_FailedCopyWithImpl<DeepSearchEventDto_Failed>(this, _$identity);



@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is DeepSearchEventDto_Failed&&(identical(other.message, message) || other.message == message));
}


@override
int get hashCode => Object.hash(runtimeType,message);

@override
String toString() {
  return 'DeepSearchEventDto.failed(message: $message)';
}


}

/// @nodoc
abstract mixin class $DeepSearchEventDto_FailedCopyWith<$Res> implements $DeepSearchEventDtoCopyWith<$Res> {
  factory $DeepSearchEventDto_FailedCopyWith(DeepSearchEventDto_Failed value, $Res Function(DeepSearchEventDto_Failed) _then) = _$DeepSearchEventDto_FailedCopyWithImpl;
@useResult
$Res call({
 String message
});




}
/// @nodoc
class _$DeepSearchEventDto_FailedCopyWithImpl<$Res>
    implements $DeepSearchEventDto_FailedCopyWith<$Res> {
  _$DeepSearchEventDto_FailedCopyWithImpl(this._self, this._then);

  final DeepSearchEventDto_Failed _self;
  final $Res Function(DeepSearchEventDto_Failed) _then;

/// Create a copy of DeepSearchEventDto
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? message = null,}) {
  return _then(DeepSearchEventDto_Failed(
message: null == message ? _self.message : message // ignore: cast_nullable_to_non_nullable
as String,
  ));
}


}

// dart format on
