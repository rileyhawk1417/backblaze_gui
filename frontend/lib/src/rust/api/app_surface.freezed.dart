// GENERATED CODE - DO NOT MODIFY BY HAND
// coverage:ignore-file
// ignore_for_file: type=lint
// ignore_for_file: unused_element, deprecated_member_use, deprecated_member_use_from_same_package, use_function_type_syntax_for_parameters, unnecessary_const, avoid_init_to_null, invalid_override_different_default_values_named, prefer_expression_function_bodies, annotate_overrides, invalid_annotation_target, unnecessary_question_mark

part of 'app_surface.dart';

// **************************************************************************
// FreezedGenerator
// **************************************************************************

// dart format off
T _$identity<T>(T value) => value;
/// @nodoc
mixin _$BridgeError {





@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is BridgeError);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
  return 'BridgeError()';
}


}

/// @nodoc
class $BridgeErrorCopyWith<$Res>  {
$BridgeErrorCopyWith(BridgeError _, $Res Function(BridgeError) __);
}


/// Adds pattern-matching-related methods to [BridgeError].
extension BridgeErrorPatterns on BridgeError {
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

@optionalTypeArgs TResult maybeMap<TResult extends Object?>({TResult Function( BridgeError_B2 value)?  b2,TResult Function( BridgeError_Transport value)?  transport,TResult Function( BridgeError_InvalidResponse value)?  invalidResponse,TResult Function( BridgeError_Local value)?  local,required TResult orElse(),}){
final _that = this;
switch (_that) {
case BridgeError_B2() when b2 != null:
return b2(_that);case BridgeError_Transport() when transport != null:
return transport(_that);case BridgeError_InvalidResponse() when invalidResponse != null:
return invalidResponse(_that);case BridgeError_Local() when local != null:
return local(_that);case _:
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

@optionalTypeArgs TResult map<TResult extends Object?>({required TResult Function( BridgeError_B2 value)  b2,required TResult Function( BridgeError_Transport value)  transport,required TResult Function( BridgeError_InvalidResponse value)  invalidResponse,required TResult Function( BridgeError_Local value)  local,}){
final _that = this;
switch (_that) {
case BridgeError_B2():
return b2(_that);case BridgeError_Transport():
return transport(_that);case BridgeError_InvalidResponse():
return invalidResponse(_that);case BridgeError_Local():
return local(_that);}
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

@optionalTypeArgs TResult? mapOrNull<TResult extends Object?>({TResult? Function( BridgeError_B2 value)?  b2,TResult? Function( BridgeError_Transport value)?  transport,TResult? Function( BridgeError_InvalidResponse value)?  invalidResponse,TResult? Function( BridgeError_Local value)?  local,}){
final _that = this;
switch (_that) {
case BridgeError_B2() when b2 != null:
return b2(_that);case BridgeError_Transport() when transport != null:
return transport(_that);case BridgeError_InvalidResponse() when invalidResponse != null:
return invalidResponse(_that);case BridgeError_Local() when local != null:
return local(_that);case _:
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

@optionalTypeArgs TResult maybeWhen<TResult extends Object?>({TResult Function( int status,  String code,  String message,  BigInt? retryAfter)?  b2,TResult Function( String message)?  transport,TResult Function( String what)?  invalidResponse,TResult Function( String message)?  local,required TResult orElse(),}) {final _that = this;
switch (_that) {
case BridgeError_B2() when b2 != null:
return b2(_that.status,_that.code,_that.message,_that.retryAfter);case BridgeError_Transport() when transport != null:
return transport(_that.message);case BridgeError_InvalidResponse() when invalidResponse != null:
return invalidResponse(_that.what);case BridgeError_Local() when local != null:
return local(_that.message);case _:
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

@optionalTypeArgs TResult when<TResult extends Object?>({required TResult Function( int status,  String code,  String message,  BigInt? retryAfter)  b2,required TResult Function( String message)  transport,required TResult Function( String what)  invalidResponse,required TResult Function( String message)  local,}) {final _that = this;
switch (_that) {
case BridgeError_B2():
return b2(_that.status,_that.code,_that.message,_that.retryAfter);case BridgeError_Transport():
return transport(_that.message);case BridgeError_InvalidResponse():
return invalidResponse(_that.what);case BridgeError_Local():
return local(_that.message);}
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

@optionalTypeArgs TResult? whenOrNull<TResult extends Object?>({TResult? Function( int status,  String code,  String message,  BigInt? retryAfter)?  b2,TResult? Function( String message)?  transport,TResult? Function( String what)?  invalidResponse,TResult? Function( String message)?  local,}) {final _that = this;
switch (_that) {
case BridgeError_B2() when b2 != null:
return b2(_that.status,_that.code,_that.message,_that.retryAfter);case BridgeError_Transport() when transport != null:
return transport(_that.message);case BridgeError_InvalidResponse() when invalidResponse != null:
return invalidResponse(_that.what);case BridgeError_Local() when local != null:
return local(_that.message);case _:
  return null;

}
}

}

/// @nodoc


class BridgeError_B2 extends BridgeError {
  const BridgeError_B2({required this.status, required this.code, required this.message, this.retryAfter}): super._();
  

 final  int status;
 final  String code;
 final  String message;
 final  BigInt? retryAfter;

/// Create a copy of BridgeError
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$BridgeError_B2CopyWith<BridgeError_B2> get copyWith => _$BridgeError_B2CopyWithImpl<BridgeError_B2>(this, _$identity);



@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is BridgeError_B2&&(identical(other.status, status) || other.status == status)&&(identical(other.code, code) || other.code == code)&&(identical(other.message, message) || other.message == message)&&(identical(other.retryAfter, retryAfter) || other.retryAfter == retryAfter));
}


@override
int get hashCode => Object.hash(runtimeType,status,code,message,retryAfter);

@override
String toString() {
  return 'BridgeError.b2(status: $status, code: $code, message: $message, retryAfter: $retryAfter)';
}


}

/// @nodoc
abstract mixin class $BridgeError_B2CopyWith<$Res> implements $BridgeErrorCopyWith<$Res> {
  factory $BridgeError_B2CopyWith(BridgeError_B2 value, $Res Function(BridgeError_B2) _then) = _$BridgeError_B2CopyWithImpl;
@useResult
$Res call({
 int status, String code, String message, BigInt? retryAfter
});




}
/// @nodoc
class _$BridgeError_B2CopyWithImpl<$Res>
    implements $BridgeError_B2CopyWith<$Res> {
  _$BridgeError_B2CopyWithImpl(this._self, this._then);

  final BridgeError_B2 _self;
  final $Res Function(BridgeError_B2) _then;

/// Create a copy of BridgeError
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? status = null,Object? code = null,Object? message = null,Object? retryAfter = freezed,}) {
  return _then(BridgeError_B2(
status: null == status ? _self.status : status // ignore: cast_nullable_to_non_nullable
as int,code: null == code ? _self.code : code // ignore: cast_nullable_to_non_nullable
as String,message: null == message ? _self.message : message // ignore: cast_nullable_to_non_nullable
as String,retryAfter: freezed == retryAfter ? _self.retryAfter : retryAfter // ignore: cast_nullable_to_non_nullable
as BigInt?,
  ));
}


}

/// @nodoc


class BridgeError_Transport extends BridgeError {
  const BridgeError_Transport({required this.message}): super._();
  

 final  String message;

/// Create a copy of BridgeError
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$BridgeError_TransportCopyWith<BridgeError_Transport> get copyWith => _$BridgeError_TransportCopyWithImpl<BridgeError_Transport>(this, _$identity);



@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is BridgeError_Transport&&(identical(other.message, message) || other.message == message));
}


@override
int get hashCode => Object.hash(runtimeType,message);

@override
String toString() {
  return 'BridgeError.transport(message: $message)';
}


}

/// @nodoc
abstract mixin class $BridgeError_TransportCopyWith<$Res> implements $BridgeErrorCopyWith<$Res> {
  factory $BridgeError_TransportCopyWith(BridgeError_Transport value, $Res Function(BridgeError_Transport) _then) = _$BridgeError_TransportCopyWithImpl;
@useResult
$Res call({
 String message
});




}
/// @nodoc
class _$BridgeError_TransportCopyWithImpl<$Res>
    implements $BridgeError_TransportCopyWith<$Res> {
  _$BridgeError_TransportCopyWithImpl(this._self, this._then);

  final BridgeError_Transport _self;
  final $Res Function(BridgeError_Transport) _then;

/// Create a copy of BridgeError
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? message = null,}) {
  return _then(BridgeError_Transport(
message: null == message ? _self.message : message // ignore: cast_nullable_to_non_nullable
as String,
  ));
}


}

/// @nodoc


class BridgeError_InvalidResponse extends BridgeError {
  const BridgeError_InvalidResponse({required this.what}): super._();
  

 final  String what;

/// Create a copy of BridgeError
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$BridgeError_InvalidResponseCopyWith<BridgeError_InvalidResponse> get copyWith => _$BridgeError_InvalidResponseCopyWithImpl<BridgeError_InvalidResponse>(this, _$identity);



@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is BridgeError_InvalidResponse&&(identical(other.what, what) || other.what == what));
}


@override
int get hashCode => Object.hash(runtimeType,what);

@override
String toString() {
  return 'BridgeError.invalidResponse(what: $what)';
}


}

/// @nodoc
abstract mixin class $BridgeError_InvalidResponseCopyWith<$Res> implements $BridgeErrorCopyWith<$Res> {
  factory $BridgeError_InvalidResponseCopyWith(BridgeError_InvalidResponse value, $Res Function(BridgeError_InvalidResponse) _then) = _$BridgeError_InvalidResponseCopyWithImpl;
@useResult
$Res call({
 String what
});




}
/// @nodoc
class _$BridgeError_InvalidResponseCopyWithImpl<$Res>
    implements $BridgeError_InvalidResponseCopyWith<$Res> {
  _$BridgeError_InvalidResponseCopyWithImpl(this._self, this._then);

  final BridgeError_InvalidResponse _self;
  final $Res Function(BridgeError_InvalidResponse) _then;

/// Create a copy of BridgeError
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? what = null,}) {
  return _then(BridgeError_InvalidResponse(
what: null == what ? _self.what : what // ignore: cast_nullable_to_non_nullable
as String,
  ));
}


}

/// @nodoc


class BridgeError_Local extends BridgeError {
  const BridgeError_Local({required this.message}): super._();
  

 final  String message;

/// Create a copy of BridgeError
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$BridgeError_LocalCopyWith<BridgeError_Local> get copyWith => _$BridgeError_LocalCopyWithImpl<BridgeError_Local>(this, _$identity);



@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is BridgeError_Local&&(identical(other.message, message) || other.message == message));
}


@override
int get hashCode => Object.hash(runtimeType,message);

@override
String toString() {
  return 'BridgeError.local(message: $message)';
}


}

/// @nodoc
abstract mixin class $BridgeError_LocalCopyWith<$Res> implements $BridgeErrorCopyWith<$Res> {
  factory $BridgeError_LocalCopyWith(BridgeError_Local value, $Res Function(BridgeError_Local) _then) = _$BridgeError_LocalCopyWithImpl;
@useResult
$Res call({
 String message
});




}
/// @nodoc
class _$BridgeError_LocalCopyWithImpl<$Res>
    implements $BridgeError_LocalCopyWith<$Res> {
  _$BridgeError_LocalCopyWithImpl(this._self, this._then);

  final BridgeError_Local _self;
  final $Res Function(BridgeError_Local) _then;

/// Create a copy of BridgeError
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? message = null,}) {
  return _then(BridgeError_Local(
message: null == message ? _self.message : message // ignore: cast_nullable_to_non_nullable
as String,
  ));
}


}

// dart format on
