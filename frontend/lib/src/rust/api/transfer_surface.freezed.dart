// GENERATED CODE - DO NOT MODIFY BY HAND
// coverage:ignore-file
// ignore_for_file: type=lint
// ignore_for_file: unused_element, deprecated_member_use, deprecated_member_use_from_same_package, use_function_type_syntax_for_parameters, unnecessary_const, avoid_init_to_null, invalid_override_different_default_values_named, prefer_expression_function_bodies, annotate_overrides, invalid_annotation_target, unnecessary_question_mark

part of 'transfer_surface.dart';

// **************************************************************************
// FreezedGenerator
// **************************************************************************

// dart format off
T _$identity<T>(T value) => value;
/// @nodoc
mixin _$JobOutcomeDto {





@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is JobOutcomeDto);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
  return 'JobOutcomeDto()';
}


}

/// @nodoc
class $JobOutcomeDtoCopyWith<$Res>  {
$JobOutcomeDtoCopyWith(JobOutcomeDto _, $Res Function(JobOutcomeDto) __);
}


/// Adds pattern-matching-related methods to [JobOutcomeDto].
extension JobOutcomeDtoPatterns on JobOutcomeDto {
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

@optionalTypeArgs TResult maybeMap<TResult extends Object?>({TResult Function( JobOutcomeDto_Completed value)?  completed,TResult Function( JobOutcomeDto_Cancelled value)?  cancelled,TResult Function( JobOutcomeDto_Failed value)?  failed,required TResult orElse(),}){
final _that = this;
switch (_that) {
case JobOutcomeDto_Completed() when completed != null:
return completed(_that);case JobOutcomeDto_Cancelled() when cancelled != null:
return cancelled(_that);case JobOutcomeDto_Failed() when failed != null:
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

@optionalTypeArgs TResult map<TResult extends Object?>({required TResult Function( JobOutcomeDto_Completed value)  completed,required TResult Function( JobOutcomeDto_Cancelled value)  cancelled,required TResult Function( JobOutcomeDto_Failed value)  failed,}){
final _that = this;
switch (_that) {
case JobOutcomeDto_Completed():
return completed(_that);case JobOutcomeDto_Cancelled():
return cancelled(_that);case JobOutcomeDto_Failed():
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

@optionalTypeArgs TResult? mapOrNull<TResult extends Object?>({TResult? Function( JobOutcomeDto_Completed value)?  completed,TResult? Function( JobOutcomeDto_Cancelled value)?  cancelled,TResult? Function( JobOutcomeDto_Failed value)?  failed,}){
final _that = this;
switch (_that) {
case JobOutcomeDto_Completed() when completed != null:
return completed(_that);case JobOutcomeDto_Cancelled() when cancelled != null:
return cancelled(_that);case JobOutcomeDto_Failed() when failed != null:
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

@optionalTypeArgs TResult maybeWhen<TResult extends Object?>({TResult Function()?  completed,TResult Function()?  cancelled,TResult Function( String message)?  failed,required TResult orElse(),}) {final _that = this;
switch (_that) {
case JobOutcomeDto_Completed() when completed != null:
return completed();case JobOutcomeDto_Cancelled() when cancelled != null:
return cancelled();case JobOutcomeDto_Failed() when failed != null:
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

@optionalTypeArgs TResult when<TResult extends Object?>({required TResult Function()  completed,required TResult Function()  cancelled,required TResult Function( String message)  failed,}) {final _that = this;
switch (_that) {
case JobOutcomeDto_Completed():
return completed();case JobOutcomeDto_Cancelled():
return cancelled();case JobOutcomeDto_Failed():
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

@optionalTypeArgs TResult? whenOrNull<TResult extends Object?>({TResult? Function()?  completed,TResult? Function()?  cancelled,TResult? Function( String message)?  failed,}) {final _that = this;
switch (_that) {
case JobOutcomeDto_Completed() when completed != null:
return completed();case JobOutcomeDto_Cancelled() when cancelled != null:
return cancelled();case JobOutcomeDto_Failed() when failed != null:
return failed(_that.message);case _:
  return null;

}
}

}

/// @nodoc


class JobOutcomeDto_Completed extends JobOutcomeDto {
  const JobOutcomeDto_Completed(): super._();
  






@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is JobOutcomeDto_Completed);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
  return 'JobOutcomeDto.completed()';
}


}




/// @nodoc


class JobOutcomeDto_Cancelled extends JobOutcomeDto {
  const JobOutcomeDto_Cancelled(): super._();
  






@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is JobOutcomeDto_Cancelled);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
  return 'JobOutcomeDto.cancelled()';
}


}




/// @nodoc


class JobOutcomeDto_Failed extends JobOutcomeDto {
  const JobOutcomeDto_Failed({required this.message}): super._();
  

 final  String message;

/// Create a copy of JobOutcomeDto
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$JobOutcomeDto_FailedCopyWith<JobOutcomeDto_Failed> get copyWith => _$JobOutcomeDto_FailedCopyWithImpl<JobOutcomeDto_Failed>(this, _$identity);



@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is JobOutcomeDto_Failed&&(identical(other.message, message) || other.message == message));
}


@override
int get hashCode => Object.hash(runtimeType,message);

@override
String toString() {
  return 'JobOutcomeDto.failed(message: $message)';
}


}

/// @nodoc
abstract mixin class $JobOutcomeDto_FailedCopyWith<$Res> implements $JobOutcomeDtoCopyWith<$Res> {
  factory $JobOutcomeDto_FailedCopyWith(JobOutcomeDto_Failed value, $Res Function(JobOutcomeDto_Failed) _then) = _$JobOutcomeDto_FailedCopyWithImpl;
@useResult
$Res call({
 String message
});




}
/// @nodoc
class _$JobOutcomeDto_FailedCopyWithImpl<$Res>
    implements $JobOutcomeDto_FailedCopyWith<$Res> {
  _$JobOutcomeDto_FailedCopyWithImpl(this._self, this._then);

  final JobOutcomeDto_Failed _self;
  final $Res Function(JobOutcomeDto_Failed) _then;

/// Create a copy of JobOutcomeDto
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? message = null,}) {
  return _then(JobOutcomeDto_Failed(
message: null == message ? _self.message : message // ignore: cast_nullable_to_non_nullable
as String,
  ));
}


}

/// @nodoc
mixin _$TransferEventDto {

 BigInt get jobId;
/// Create a copy of TransferEventDto
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$TransferEventDtoCopyWith<TransferEventDto> get copyWith => _$TransferEventDtoCopyWithImpl<TransferEventDto>(this as TransferEventDto, _$identity);



@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is TransferEventDto&&(identical(other.jobId, jobId) || other.jobId == jobId));
}


@override
int get hashCode => Object.hash(runtimeType,jobId);

@override
String toString() {
  return 'TransferEventDto(jobId: $jobId)';
}


}

/// @nodoc
abstract mixin class $TransferEventDtoCopyWith<$Res>  {
  factory $TransferEventDtoCopyWith(TransferEventDto value, $Res Function(TransferEventDto) _then) = _$TransferEventDtoCopyWithImpl;
@useResult
$Res call({
 BigInt jobId
});




}
/// @nodoc
class _$TransferEventDtoCopyWithImpl<$Res>
    implements $TransferEventDtoCopyWith<$Res> {
  _$TransferEventDtoCopyWithImpl(this._self, this._then);

  final TransferEventDto _self;
  final $Res Function(TransferEventDto) _then;

/// Create a copy of TransferEventDto
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') @override $Res call({Object? jobId = null,}) {
  return _then(_self.copyWith(
jobId: null == jobId ? _self.jobId : jobId // ignore: cast_nullable_to_non_nullable
as BigInt,
  ));
}

}


/// Adds pattern-matching-related methods to [TransferEventDto].
extension TransferEventDtoPatterns on TransferEventDto {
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

@optionalTypeArgs TResult maybeMap<TResult extends Object?>({TResult Function( TransferEventDto_Queued value)?  queued,TResult Function( TransferEventDto_StateChanged value)?  stateChanged,TResult Function( TransferEventDto_Progress value)?  progress,TResult Function( TransferEventDto_RetryScheduled value)?  retryScheduled,TResult Function( TransferEventDto_Completed value)?  completed,TResult Function( TransferEventDto_Failed value)?  failed,required TResult orElse(),}){
final _that = this;
switch (_that) {
case TransferEventDto_Queued() when queued != null:
return queued(_that);case TransferEventDto_StateChanged() when stateChanged != null:
return stateChanged(_that);case TransferEventDto_Progress() when progress != null:
return progress(_that);case TransferEventDto_RetryScheduled() when retryScheduled != null:
return retryScheduled(_that);case TransferEventDto_Completed() when completed != null:
return completed(_that);case TransferEventDto_Failed() when failed != null:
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

@optionalTypeArgs TResult map<TResult extends Object?>({required TResult Function( TransferEventDto_Queued value)  queued,required TResult Function( TransferEventDto_StateChanged value)  stateChanged,required TResult Function( TransferEventDto_Progress value)  progress,required TResult Function( TransferEventDto_RetryScheduled value)  retryScheduled,required TResult Function( TransferEventDto_Completed value)  completed,required TResult Function( TransferEventDto_Failed value)  failed,}){
final _that = this;
switch (_that) {
case TransferEventDto_Queued():
return queued(_that);case TransferEventDto_StateChanged():
return stateChanged(_that);case TransferEventDto_Progress():
return progress(_that);case TransferEventDto_RetryScheduled():
return retryScheduled(_that);case TransferEventDto_Completed():
return completed(_that);case TransferEventDto_Failed():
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

@optionalTypeArgs TResult? mapOrNull<TResult extends Object?>({TResult? Function( TransferEventDto_Queued value)?  queued,TResult? Function( TransferEventDto_StateChanged value)?  stateChanged,TResult? Function( TransferEventDto_Progress value)?  progress,TResult? Function( TransferEventDto_RetryScheduled value)?  retryScheduled,TResult? Function( TransferEventDto_Completed value)?  completed,TResult? Function( TransferEventDto_Failed value)?  failed,}){
final _that = this;
switch (_that) {
case TransferEventDto_Queued() when queued != null:
return queued(_that);case TransferEventDto_StateChanged() when stateChanged != null:
return stateChanged(_that);case TransferEventDto_Progress() when progress != null:
return progress(_that);case TransferEventDto_RetryScheduled() when retryScheduled != null:
return retryScheduled(_that);case TransferEventDto_Completed() when completed != null:
return completed(_that);case TransferEventDto_Failed() when failed != null:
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

@optionalTypeArgs TResult maybeWhen<TResult extends Object?>({TResult Function( BigInt jobId,  BigInt connectionId,  String name,  JobKindDto kind)?  queued,TResult Function( BigInt jobId,  JobStateDto from,  JobStateDto to)?  stateChanged,TResult Function( BigInt jobId,  BigInt bytesDone,  BigInt bytesTotal)?  progress,TResult Function( BigInt jobId,  int attempt,  BigInt delayMs,  String reason)?  retryScheduled,TResult Function( BigInt jobId,  JobOutcomeDto outcome)?  completed,TResult Function( BigInt jobId,  String error)?  failed,required TResult orElse(),}) {final _that = this;
switch (_that) {
case TransferEventDto_Queued() when queued != null:
return queued(_that.jobId,_that.connectionId,_that.name,_that.kind);case TransferEventDto_StateChanged() when stateChanged != null:
return stateChanged(_that.jobId,_that.from,_that.to);case TransferEventDto_Progress() when progress != null:
return progress(_that.jobId,_that.bytesDone,_that.bytesTotal);case TransferEventDto_RetryScheduled() when retryScheduled != null:
return retryScheduled(_that.jobId,_that.attempt,_that.delayMs,_that.reason);case TransferEventDto_Completed() when completed != null:
return completed(_that.jobId,_that.outcome);case TransferEventDto_Failed() when failed != null:
return failed(_that.jobId,_that.error);case _:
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

@optionalTypeArgs TResult when<TResult extends Object?>({required TResult Function( BigInt jobId,  BigInt connectionId,  String name,  JobKindDto kind)  queued,required TResult Function( BigInt jobId,  JobStateDto from,  JobStateDto to)  stateChanged,required TResult Function( BigInt jobId,  BigInt bytesDone,  BigInt bytesTotal)  progress,required TResult Function( BigInt jobId,  int attempt,  BigInt delayMs,  String reason)  retryScheduled,required TResult Function( BigInt jobId,  JobOutcomeDto outcome)  completed,required TResult Function( BigInt jobId,  String error)  failed,}) {final _that = this;
switch (_that) {
case TransferEventDto_Queued():
return queued(_that.jobId,_that.connectionId,_that.name,_that.kind);case TransferEventDto_StateChanged():
return stateChanged(_that.jobId,_that.from,_that.to);case TransferEventDto_Progress():
return progress(_that.jobId,_that.bytesDone,_that.bytesTotal);case TransferEventDto_RetryScheduled():
return retryScheduled(_that.jobId,_that.attempt,_that.delayMs,_that.reason);case TransferEventDto_Completed():
return completed(_that.jobId,_that.outcome);case TransferEventDto_Failed():
return failed(_that.jobId,_that.error);}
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

@optionalTypeArgs TResult? whenOrNull<TResult extends Object?>({TResult? Function( BigInt jobId,  BigInt connectionId,  String name,  JobKindDto kind)?  queued,TResult? Function( BigInt jobId,  JobStateDto from,  JobStateDto to)?  stateChanged,TResult? Function( BigInt jobId,  BigInt bytesDone,  BigInt bytesTotal)?  progress,TResult? Function( BigInt jobId,  int attempt,  BigInt delayMs,  String reason)?  retryScheduled,TResult? Function( BigInt jobId,  JobOutcomeDto outcome)?  completed,TResult? Function( BigInt jobId,  String error)?  failed,}) {final _that = this;
switch (_that) {
case TransferEventDto_Queued() when queued != null:
return queued(_that.jobId,_that.connectionId,_that.name,_that.kind);case TransferEventDto_StateChanged() when stateChanged != null:
return stateChanged(_that.jobId,_that.from,_that.to);case TransferEventDto_Progress() when progress != null:
return progress(_that.jobId,_that.bytesDone,_that.bytesTotal);case TransferEventDto_RetryScheduled() when retryScheduled != null:
return retryScheduled(_that.jobId,_that.attempt,_that.delayMs,_that.reason);case TransferEventDto_Completed() when completed != null:
return completed(_that.jobId,_that.outcome);case TransferEventDto_Failed() when failed != null:
return failed(_that.jobId,_that.error);case _:
  return null;

}
}

}

/// @nodoc


class TransferEventDto_Queued extends TransferEventDto {
  const TransferEventDto_Queued({required this.jobId, required this.connectionId, required this.name, required this.kind}): super._();
  

@override final  BigInt jobId;
 final  BigInt connectionId;
 final  String name;
 final  JobKindDto kind;

/// Create a copy of TransferEventDto
/// with the given fields replaced by the non-null parameter values.
@override @JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$TransferEventDto_QueuedCopyWith<TransferEventDto_Queued> get copyWith => _$TransferEventDto_QueuedCopyWithImpl<TransferEventDto_Queued>(this, _$identity);



@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is TransferEventDto_Queued&&(identical(other.jobId, jobId) || other.jobId == jobId)&&(identical(other.connectionId, connectionId) || other.connectionId == connectionId)&&(identical(other.name, name) || other.name == name)&&(identical(other.kind, kind) || other.kind == kind));
}


@override
int get hashCode => Object.hash(runtimeType,jobId,connectionId,name,kind);

@override
String toString() {
  return 'TransferEventDto.queued(jobId: $jobId, connectionId: $connectionId, name: $name, kind: $kind)';
}


}

/// @nodoc
abstract mixin class $TransferEventDto_QueuedCopyWith<$Res> implements $TransferEventDtoCopyWith<$Res> {
  factory $TransferEventDto_QueuedCopyWith(TransferEventDto_Queued value, $Res Function(TransferEventDto_Queued) _then) = _$TransferEventDto_QueuedCopyWithImpl;
@override @useResult
$Res call({
 BigInt jobId, BigInt connectionId, String name, JobKindDto kind
});




}
/// @nodoc
class _$TransferEventDto_QueuedCopyWithImpl<$Res>
    implements $TransferEventDto_QueuedCopyWith<$Res> {
  _$TransferEventDto_QueuedCopyWithImpl(this._self, this._then);

  final TransferEventDto_Queued _self;
  final $Res Function(TransferEventDto_Queued) _then;

/// Create a copy of TransferEventDto
/// with the given fields replaced by the non-null parameter values.
@override @pragma('vm:prefer-inline') $Res call({Object? jobId = null,Object? connectionId = null,Object? name = null,Object? kind = null,}) {
  return _then(TransferEventDto_Queued(
jobId: null == jobId ? _self.jobId : jobId // ignore: cast_nullable_to_non_nullable
as BigInt,connectionId: null == connectionId ? _self.connectionId : connectionId // ignore: cast_nullable_to_non_nullable
as BigInt,name: null == name ? _self.name : name // ignore: cast_nullable_to_non_nullable
as String,kind: null == kind ? _self.kind : kind // ignore: cast_nullable_to_non_nullable
as JobKindDto,
  ));
}


}

/// @nodoc


class TransferEventDto_StateChanged extends TransferEventDto {
  const TransferEventDto_StateChanged({required this.jobId, required this.from, required this.to}): super._();
  

@override final  BigInt jobId;
 final  JobStateDto from;
 final  JobStateDto to;

/// Create a copy of TransferEventDto
/// with the given fields replaced by the non-null parameter values.
@override @JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$TransferEventDto_StateChangedCopyWith<TransferEventDto_StateChanged> get copyWith => _$TransferEventDto_StateChangedCopyWithImpl<TransferEventDto_StateChanged>(this, _$identity);



@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is TransferEventDto_StateChanged&&(identical(other.jobId, jobId) || other.jobId == jobId)&&(identical(other.from, from) || other.from == from)&&(identical(other.to, to) || other.to == to));
}


@override
int get hashCode => Object.hash(runtimeType,jobId,from,to);

@override
String toString() {
  return 'TransferEventDto.stateChanged(jobId: $jobId, from: $from, to: $to)';
}


}

/// @nodoc
abstract mixin class $TransferEventDto_StateChangedCopyWith<$Res> implements $TransferEventDtoCopyWith<$Res> {
  factory $TransferEventDto_StateChangedCopyWith(TransferEventDto_StateChanged value, $Res Function(TransferEventDto_StateChanged) _then) = _$TransferEventDto_StateChangedCopyWithImpl;
@override @useResult
$Res call({
 BigInt jobId, JobStateDto from, JobStateDto to
});




}
/// @nodoc
class _$TransferEventDto_StateChangedCopyWithImpl<$Res>
    implements $TransferEventDto_StateChangedCopyWith<$Res> {
  _$TransferEventDto_StateChangedCopyWithImpl(this._self, this._then);

  final TransferEventDto_StateChanged _self;
  final $Res Function(TransferEventDto_StateChanged) _then;

/// Create a copy of TransferEventDto
/// with the given fields replaced by the non-null parameter values.
@override @pragma('vm:prefer-inline') $Res call({Object? jobId = null,Object? from = null,Object? to = null,}) {
  return _then(TransferEventDto_StateChanged(
jobId: null == jobId ? _self.jobId : jobId // ignore: cast_nullable_to_non_nullable
as BigInt,from: null == from ? _self.from : from // ignore: cast_nullable_to_non_nullable
as JobStateDto,to: null == to ? _self.to : to // ignore: cast_nullable_to_non_nullable
as JobStateDto,
  ));
}


}

/// @nodoc


class TransferEventDto_Progress extends TransferEventDto {
  const TransferEventDto_Progress({required this.jobId, required this.bytesDone, required this.bytesTotal}): super._();
  

@override final  BigInt jobId;
 final  BigInt bytesDone;
 final  BigInt bytesTotal;

/// Create a copy of TransferEventDto
/// with the given fields replaced by the non-null parameter values.
@override @JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$TransferEventDto_ProgressCopyWith<TransferEventDto_Progress> get copyWith => _$TransferEventDto_ProgressCopyWithImpl<TransferEventDto_Progress>(this, _$identity);



@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is TransferEventDto_Progress&&(identical(other.jobId, jobId) || other.jobId == jobId)&&(identical(other.bytesDone, bytesDone) || other.bytesDone == bytesDone)&&(identical(other.bytesTotal, bytesTotal) || other.bytesTotal == bytesTotal));
}


@override
int get hashCode => Object.hash(runtimeType,jobId,bytesDone,bytesTotal);

@override
String toString() {
  return 'TransferEventDto.progress(jobId: $jobId, bytesDone: $bytesDone, bytesTotal: $bytesTotal)';
}


}

/// @nodoc
abstract mixin class $TransferEventDto_ProgressCopyWith<$Res> implements $TransferEventDtoCopyWith<$Res> {
  factory $TransferEventDto_ProgressCopyWith(TransferEventDto_Progress value, $Res Function(TransferEventDto_Progress) _then) = _$TransferEventDto_ProgressCopyWithImpl;
@override @useResult
$Res call({
 BigInt jobId, BigInt bytesDone, BigInt bytesTotal
});




}
/// @nodoc
class _$TransferEventDto_ProgressCopyWithImpl<$Res>
    implements $TransferEventDto_ProgressCopyWith<$Res> {
  _$TransferEventDto_ProgressCopyWithImpl(this._self, this._then);

  final TransferEventDto_Progress _self;
  final $Res Function(TransferEventDto_Progress) _then;

/// Create a copy of TransferEventDto
/// with the given fields replaced by the non-null parameter values.
@override @pragma('vm:prefer-inline') $Res call({Object? jobId = null,Object? bytesDone = null,Object? bytesTotal = null,}) {
  return _then(TransferEventDto_Progress(
jobId: null == jobId ? _self.jobId : jobId // ignore: cast_nullable_to_non_nullable
as BigInt,bytesDone: null == bytesDone ? _self.bytesDone : bytesDone // ignore: cast_nullable_to_non_nullable
as BigInt,bytesTotal: null == bytesTotal ? _self.bytesTotal : bytesTotal // ignore: cast_nullable_to_non_nullable
as BigInt,
  ));
}


}

/// @nodoc


class TransferEventDto_RetryScheduled extends TransferEventDto {
  const TransferEventDto_RetryScheduled({required this.jobId, required this.attempt, required this.delayMs, required this.reason}): super._();
  

@override final  BigInt jobId;
 final  int attempt;
 final  BigInt delayMs;
 final  String reason;

/// Create a copy of TransferEventDto
/// with the given fields replaced by the non-null parameter values.
@override @JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$TransferEventDto_RetryScheduledCopyWith<TransferEventDto_RetryScheduled> get copyWith => _$TransferEventDto_RetryScheduledCopyWithImpl<TransferEventDto_RetryScheduled>(this, _$identity);



@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is TransferEventDto_RetryScheduled&&(identical(other.jobId, jobId) || other.jobId == jobId)&&(identical(other.attempt, attempt) || other.attempt == attempt)&&(identical(other.delayMs, delayMs) || other.delayMs == delayMs)&&(identical(other.reason, reason) || other.reason == reason));
}


@override
int get hashCode => Object.hash(runtimeType,jobId,attempt,delayMs,reason);

@override
String toString() {
  return 'TransferEventDto.retryScheduled(jobId: $jobId, attempt: $attempt, delayMs: $delayMs, reason: $reason)';
}


}

/// @nodoc
abstract mixin class $TransferEventDto_RetryScheduledCopyWith<$Res> implements $TransferEventDtoCopyWith<$Res> {
  factory $TransferEventDto_RetryScheduledCopyWith(TransferEventDto_RetryScheduled value, $Res Function(TransferEventDto_RetryScheduled) _then) = _$TransferEventDto_RetryScheduledCopyWithImpl;
@override @useResult
$Res call({
 BigInt jobId, int attempt, BigInt delayMs, String reason
});




}
/// @nodoc
class _$TransferEventDto_RetryScheduledCopyWithImpl<$Res>
    implements $TransferEventDto_RetryScheduledCopyWith<$Res> {
  _$TransferEventDto_RetryScheduledCopyWithImpl(this._self, this._then);

  final TransferEventDto_RetryScheduled _self;
  final $Res Function(TransferEventDto_RetryScheduled) _then;

/// Create a copy of TransferEventDto
/// with the given fields replaced by the non-null parameter values.
@override @pragma('vm:prefer-inline') $Res call({Object? jobId = null,Object? attempt = null,Object? delayMs = null,Object? reason = null,}) {
  return _then(TransferEventDto_RetryScheduled(
jobId: null == jobId ? _self.jobId : jobId // ignore: cast_nullable_to_non_nullable
as BigInt,attempt: null == attempt ? _self.attempt : attempt // ignore: cast_nullable_to_non_nullable
as int,delayMs: null == delayMs ? _self.delayMs : delayMs // ignore: cast_nullable_to_non_nullable
as BigInt,reason: null == reason ? _self.reason : reason // ignore: cast_nullable_to_non_nullable
as String,
  ));
}


}

/// @nodoc


class TransferEventDto_Completed extends TransferEventDto {
  const TransferEventDto_Completed({required this.jobId, required this.outcome}): super._();
  

@override final  BigInt jobId;
 final  JobOutcomeDto outcome;

/// Create a copy of TransferEventDto
/// with the given fields replaced by the non-null parameter values.
@override @JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$TransferEventDto_CompletedCopyWith<TransferEventDto_Completed> get copyWith => _$TransferEventDto_CompletedCopyWithImpl<TransferEventDto_Completed>(this, _$identity);



@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is TransferEventDto_Completed&&(identical(other.jobId, jobId) || other.jobId == jobId)&&(identical(other.outcome, outcome) || other.outcome == outcome));
}


@override
int get hashCode => Object.hash(runtimeType,jobId,outcome);

@override
String toString() {
  return 'TransferEventDto.completed(jobId: $jobId, outcome: $outcome)';
}


}

/// @nodoc
abstract mixin class $TransferEventDto_CompletedCopyWith<$Res> implements $TransferEventDtoCopyWith<$Res> {
  factory $TransferEventDto_CompletedCopyWith(TransferEventDto_Completed value, $Res Function(TransferEventDto_Completed) _then) = _$TransferEventDto_CompletedCopyWithImpl;
@override @useResult
$Res call({
 BigInt jobId, JobOutcomeDto outcome
});


$JobOutcomeDtoCopyWith<$Res> get outcome;

}
/// @nodoc
class _$TransferEventDto_CompletedCopyWithImpl<$Res>
    implements $TransferEventDto_CompletedCopyWith<$Res> {
  _$TransferEventDto_CompletedCopyWithImpl(this._self, this._then);

  final TransferEventDto_Completed _self;
  final $Res Function(TransferEventDto_Completed) _then;

/// Create a copy of TransferEventDto
/// with the given fields replaced by the non-null parameter values.
@override @pragma('vm:prefer-inline') $Res call({Object? jobId = null,Object? outcome = null,}) {
  return _then(TransferEventDto_Completed(
jobId: null == jobId ? _self.jobId : jobId // ignore: cast_nullable_to_non_nullable
as BigInt,outcome: null == outcome ? _self.outcome : outcome // ignore: cast_nullable_to_non_nullable
as JobOutcomeDto,
  ));
}

/// Create a copy of TransferEventDto
/// with the given fields replaced by the non-null parameter values.
@override
@pragma('vm:prefer-inline')
$JobOutcomeDtoCopyWith<$Res> get outcome {
  
  return $JobOutcomeDtoCopyWith<$Res>(_self.outcome, (value) {
    return _then(_self.copyWith(outcome: value));
  });
}
}

/// @nodoc


class TransferEventDto_Failed extends TransferEventDto {
  const TransferEventDto_Failed({required this.jobId, required this.error}): super._();
  

@override final  BigInt jobId;
 final  String error;

/// Create a copy of TransferEventDto
/// with the given fields replaced by the non-null parameter values.
@override @JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$TransferEventDto_FailedCopyWith<TransferEventDto_Failed> get copyWith => _$TransferEventDto_FailedCopyWithImpl<TransferEventDto_Failed>(this, _$identity);



@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is TransferEventDto_Failed&&(identical(other.jobId, jobId) || other.jobId == jobId)&&(identical(other.error, error) || other.error == error));
}


@override
int get hashCode => Object.hash(runtimeType,jobId,error);

@override
String toString() {
  return 'TransferEventDto.failed(jobId: $jobId, error: $error)';
}


}

/// @nodoc
abstract mixin class $TransferEventDto_FailedCopyWith<$Res> implements $TransferEventDtoCopyWith<$Res> {
  factory $TransferEventDto_FailedCopyWith(TransferEventDto_Failed value, $Res Function(TransferEventDto_Failed) _then) = _$TransferEventDto_FailedCopyWithImpl;
@override @useResult
$Res call({
 BigInt jobId, String error
});




}
/// @nodoc
class _$TransferEventDto_FailedCopyWithImpl<$Res>
    implements $TransferEventDto_FailedCopyWith<$Res> {
  _$TransferEventDto_FailedCopyWithImpl(this._self, this._then);

  final TransferEventDto_Failed _self;
  final $Res Function(TransferEventDto_Failed) _then;

/// Create a copy of TransferEventDto
/// with the given fields replaced by the non-null parameter values.
@override @pragma('vm:prefer-inline') $Res call({Object? jobId = null,Object? error = null,}) {
  return _then(TransferEventDto_Failed(
jobId: null == jobId ? _self.jobId : jobId // ignore: cast_nullable_to_non_nullable
as BigInt,error: null == error ? _self.error : error // ignore: cast_nullable_to_non_nullable
as String,
  ));
}


}

// dart format on
