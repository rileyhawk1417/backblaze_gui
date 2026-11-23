// GENERATED CODE - DO NOT MODIFY BY HAND
// coverage:ignore-file
// ignore_for_file: type=lint
// ignore_for_file: unused_element, deprecated_member_use, deprecated_member_use_from_same_package, use_function_type_syntax_for_parameters, unnecessary_const, avoid_init_to_null, invalid_override_different_default_values_named, prefer_expression_function_bodies, annotate_overrides, invalid_annotation_target, unnecessary_question_mark

part of 'boundary_lab.dart';

// **************************************************************************
// FreezedGenerator
// **************************************************************************

// dart format off
T _$identity<T>(T value) => value;
/// @nodoc
mixin _$LabError {





@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is LabError);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
  return 'LabError()';
}


}

/// @nodoc
class $LabErrorCopyWith<$Res>  {
$LabErrorCopyWith(LabError _, $Res Function(LabError) __);
}


/// Adds pattern-matching-related methods to [LabError].
extension LabErrorPatterns on LabError {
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

@optionalTypeArgs TResult maybeMap<TResult extends Object?>({TResult Function( LabError_Forbidden value)?  forbidden,TResult Function( LabError_Throttled value)?  throttled,TResult Function( LabError_Internal value)?  internal,required TResult orElse(),}){
final _that = this;
switch (_that) {
case LabError_Forbidden() when forbidden != null:
return forbidden(_that);case LabError_Throttled() when throttled != null:
return throttled(_that);case LabError_Internal() when internal != null:
return internal(_that);case _:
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

@optionalTypeArgs TResult map<TResult extends Object?>({required TResult Function( LabError_Forbidden value)  forbidden,required TResult Function( LabError_Throttled value)  throttled,required TResult Function( LabError_Internal value)  internal,}){
final _that = this;
switch (_that) {
case LabError_Forbidden():
return forbidden(_that);case LabError_Throttled():
return throttled(_that);case LabError_Internal():
return internal(_that);}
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

@optionalTypeArgs TResult? mapOrNull<TResult extends Object?>({TResult? Function( LabError_Forbidden value)?  forbidden,TResult? Function( LabError_Throttled value)?  throttled,TResult? Function( LabError_Internal value)?  internal,}){
final _that = this;
switch (_that) {
case LabError_Forbidden() when forbidden != null:
return forbidden(_that);case LabError_Throttled() when throttled != null:
return throttled(_that);case LabError_Internal() when internal != null:
return internal(_that);case _:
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

@optionalTypeArgs TResult maybeWhen<TResult extends Object?>({TResult Function( String field0)?  forbidden,TResult Function( BigInt retrySecs)?  throttled,TResult Function()?  internal,required TResult orElse(),}) {final _that = this;
switch (_that) {
case LabError_Forbidden() when forbidden != null:
return forbidden(_that.field0);case LabError_Throttled() when throttled != null:
return throttled(_that.retrySecs);case LabError_Internal() when internal != null:
return internal();case _:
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

@optionalTypeArgs TResult when<TResult extends Object?>({required TResult Function( String field0)  forbidden,required TResult Function( BigInt retrySecs)  throttled,required TResult Function()  internal,}) {final _that = this;
switch (_that) {
case LabError_Forbidden():
return forbidden(_that.field0);case LabError_Throttled():
return throttled(_that.retrySecs);case LabError_Internal():
return internal();}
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

@optionalTypeArgs TResult? whenOrNull<TResult extends Object?>({TResult? Function( String field0)?  forbidden,TResult? Function( BigInt retrySecs)?  throttled,TResult? Function()?  internal,}) {final _that = this;
switch (_that) {
case LabError_Forbidden() when forbidden != null:
return forbidden(_that.field0);case LabError_Throttled() when throttled != null:
return throttled(_that.retrySecs);case LabError_Internal() when internal != null:
return internal();case _:
  return null;

}
}

}

/// @nodoc


class LabError_Forbidden extends LabError {
  const LabError_Forbidden(this.field0): super._();
  

 final  String field0;

/// Create a copy of LabError
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$LabError_ForbiddenCopyWith<LabError_Forbidden> get copyWith => _$LabError_ForbiddenCopyWithImpl<LabError_Forbidden>(this, _$identity);



@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is LabError_Forbidden&&(identical(other.field0, field0) || other.field0 == field0));
}


@override
int get hashCode => Object.hash(runtimeType,field0);

@override
String toString() {
  return 'LabError.forbidden(field0: $field0)';
}


}

/// @nodoc
abstract mixin class $LabError_ForbiddenCopyWith<$Res> implements $LabErrorCopyWith<$Res> {
  factory $LabError_ForbiddenCopyWith(LabError_Forbidden value, $Res Function(LabError_Forbidden) _then) = _$LabError_ForbiddenCopyWithImpl;
@useResult
$Res call({
 String field0
});




}
/// @nodoc
class _$LabError_ForbiddenCopyWithImpl<$Res>
    implements $LabError_ForbiddenCopyWith<$Res> {
  _$LabError_ForbiddenCopyWithImpl(this._self, this._then);

  final LabError_Forbidden _self;
  final $Res Function(LabError_Forbidden) _then;

/// Create a copy of LabError
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? field0 = null,}) {
  return _then(LabError_Forbidden(
null == field0 ? _self.field0 : field0 // ignore: cast_nullable_to_non_nullable
as String,
  ));
}


}

/// @nodoc


class LabError_Throttled extends LabError {
  const LabError_Throttled({required this.retrySecs}): super._();
  

 final  BigInt retrySecs;

/// Create a copy of LabError
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$LabError_ThrottledCopyWith<LabError_Throttled> get copyWith => _$LabError_ThrottledCopyWithImpl<LabError_Throttled>(this, _$identity);



@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is LabError_Throttled&&(identical(other.retrySecs, retrySecs) || other.retrySecs == retrySecs));
}


@override
int get hashCode => Object.hash(runtimeType,retrySecs);

@override
String toString() {
  return 'LabError.throttled(retrySecs: $retrySecs)';
}


}

/// @nodoc
abstract mixin class $LabError_ThrottledCopyWith<$Res> implements $LabErrorCopyWith<$Res> {
  factory $LabError_ThrottledCopyWith(LabError_Throttled value, $Res Function(LabError_Throttled) _then) = _$LabError_ThrottledCopyWithImpl;
@useResult
$Res call({
 BigInt retrySecs
});




}
/// @nodoc
class _$LabError_ThrottledCopyWithImpl<$Res>
    implements $LabError_ThrottledCopyWith<$Res> {
  _$LabError_ThrottledCopyWithImpl(this._self, this._then);

  final LabError_Throttled _self;
  final $Res Function(LabError_Throttled) _then;

/// Create a copy of LabError
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? retrySecs = null,}) {
  return _then(LabError_Throttled(
retrySecs: null == retrySecs ? _self.retrySecs : retrySecs // ignore: cast_nullable_to_non_nullable
as BigInt,
  ));
}


}

/// @nodoc


class LabError_Internal extends LabError {
  const LabError_Internal(): super._();
  






@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is LabError_Internal);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
  return 'LabError.internal()';
}


}




// dart format on
