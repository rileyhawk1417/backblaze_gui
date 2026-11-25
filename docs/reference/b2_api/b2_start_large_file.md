---
source: https://www.backblaze.com/apidocs/b2-start-large-file
fetched: 2026-11-24
api: "B2 Native API (v4)"
---

<div>

### Prepares parts of a large file for uploading

<div class="section infoBox" style="font-size:1.0625rem;word-break:break-word">

\n

<div class="title">

NOTE:

</div>

\n

<div class="content">

\n

If `serverSideEncryption` is omitted, Backblaze starts the large file with SSE-B2 when the bucket is enabled. The selected encryption applies to every uploaded or copied part.

\n

For more information, see [Server-Side Encryption](https://www.backblaze.com/docs/cloud-storage-server-side-encryption).

\n

</div>

\n

</div>

<div class="section warningBox" style="font-size:1.0625rem; word-break: break-word;">

<div class="title">

Warning

</div>

<div class="content">

Do not include Protected Health Information (PHI) or Personally Identifiable Information (PII) in bucket names; object, file, or folder names; or other metadata. This metadata is not encrypted in a way that meets Health Insurance Portability and Accountability Act (HIPAA) protection requirements for PHI/PII data, and it is not generally encrypted in client-side encryption architectures.

</div>

</div>

The file name and file info must fit within a 7,000 byte limit. For files that are uploaded with [Server-Side Encryption](https://www.backblaze.com/docs/cloud-storage-enable-server-side-encryption-with-the-native-api) and/or to [Object Lock](https://www.backblaze.com/docs/cloud-storage-enable-object-lock-with-the-native-api)-enabled buckets, the size limit is reduced to 2,048 bytes. See [Files](https://www.backblaze.com/docs/cloud-storage-files) for further details about HTTP header size limit.

------------------------------------------------------------------------

### NOTE:

This API endpoint can be called using a `GET` request by converting the parameters in the request body to query parameters.

------------------------------------------------------------------------

### API Versions

#### v2: Consistent file structures (Sept 13, 2018)

Now returns action ("start"), contentLength (0), and contentSha1 ("none").

#### v1: Application keys (July 26, 2018)

Incompatible change: After calling [b2_authorize_account](https://www.backblaze.com/apidocs/b2-authorize-account) with an application key that does not have the right permissions, this call will return a 401 Unauthorized.

#### v1: Original release (September 22, 2015)

\

For information on all API versions, view our [API changelog.](https://www.backblaze.com/docs/cloud-storage-native-api-versions)

\n

</div>

\n

An account authorization token, obtained from [b2_authorize_account](https://www.backblaze.com/apidocs/b2-authorize-account). The token must have the `writeFiles` capability.

\n

The MIME type of the content of the file, which will be returned in the `Content-Type` header when downloading the file. Use the Content-Type `b2/x-auto` to automatically set the stored `Content-Type` post upload. In the case where a file extension is absent or the lookup fails, the `Content-Type` is set to `application/octet-stream`. The `Content-Type` mappings can be perused [here](https://www.backblaze.com/docs/cloud-storage-b2-content-type-mappings).

\n

<div class="section infoBox" style="font-size:1.0625rem; word-break: break-word; width: 100%;">

<div class="title">

</div>

<div class="content">

To enable the Custom Upload Timestamp feature on your account, please [contact support](https://www.backblaze.com/company/contact) and provide the start and end dates for your migration.

</div>

</div>

\n

If this is present, B2 will use it as the value of the upload timestamp. The value should be a base 10 number that represents a UTC time when the original source file was uploaded. It is a base 10 number of milliseconds since midnight, January 1st, 1970 UTC. This fits in a 64-bit integer, such as the type `long` in Java, and so it can be passed directly into the Java call `Date.setTime(long time)`. The value must not use a date that is set to a time in the future. If the value is null, it will be ignored.

\n

**Note:** The timestamp should not interfere with the bucket lifecycle rules.

For example, a conflict between the timestamp and a lifecycle rule, such as `daysFromStartingToCancelingUnfinishedLargeFiles`, may also result in a large file upload being canceled.

\n

A JSON object holding the name/value pairs for the custom file info.

If the original source of the file being uploaded has a last modified time concept, Backblaze recommends using `src_last_modified_millis` as the name, and a string holding the base 10 number number of milliseconds since midnight, January 1, 1970 UTC. This fits in a 64 bit integer such as the type "long" in the programming language Java. It is intended to be compatible with Java's time long. For example, it can be passed directly into the Java call Date.setTime(long time).

If the caller knows the SHA1 of the entire large file being uploaded, Backblaze recommends using `large_file_sha1` as the name, and a 40 byte hex string representing the SHA1.

To set the Content-Disposition header provided when the file is downloaded, set 'b2-content-disposition'. (It may be overridden by a value given in the download request.) The value must match the grammar specified in RFC 6266. Parameter continuations are not supported. 'Extended-value's are supported for charset 'UTF-8' (case-insensitive) when the language is empty. Note that this file info will not be included in downloads as a x-bz-info-b2-content-disposition header. Instead, it (or the value specified in a request) will be in the Content-Disposition header.

To set the Content-Language header provided when the file is downloaded, set 'b2-content-language'. The value must match the grammar specified in RFC 2616. Note that this file info will not be included in downloads as a x-bz-info-b2-content-language header. Instead, it (or the value specified in a request) will be in the Content-Language header.

To set the Expires header provided when the file is downloaded, set 'b2-expires'. The value must match the grammar specified in RFC 2616. Note that this file info will not be included in downloads as a x-bz-info-b2-expires header. Instead, it (or the value specified in a request) will be in the Expires header.

To set the Cache-Control header provided when the file is downloaded, set 'b2-cache-control'. The value must match the grammar specified in RFC 2616. Note that this file info will not be included in downloads as a x-bz-info-b2-cache-control header. Instead, it (or the value specified in a request) will be in the Cache-Control header.

To set the Content-Encoding header provided when the file is downloaded, set 'b2-content-encoding'. The value must match the grammar specified in RFC 2616. Note that this file info will not be included in downloads as a x-bz-info-b2-content-encoding header. Instead, it (or the value specified in a request) will be in the Content-Encoding header.

\n

If present, specifies the Object Lock retention settings for the file. Setting the value requires the `writeFileRetentions` capability and that the bucket is Object Lock-enabled. See [Object Lock](https://www.backblaze.com/docs/cloud-storage-enable-object-lock-with-the-native-api) for details.

\n

If present, specifies the Object Lock legal hold status for the file. Setting the value requires the `writeFileLegalHolds` capability and that the bucket is Object Lock-enabled. [Object Lock](https://www.backblaze.com/docs/cloud-storage-enable-object-lock-with-the-native-api) for details.

\n

The Object Lock retention settings for this file, if any.\
This field is filtered based on application key capabilities; the `readFileRetentions` capability is required to access the value. See [Object Lock](https://www.backblaze.com/docs/cloud-storage-enable-object-lock-with-the-native-api) for more details on response structure.\
This field is omitted when the action is "hide" or "folder".

\n

The Object Lock legal hold status for this file, if any.\
This field is filtered based on application key capabilities; the `readFileLegalHolds` capability is required to access the value. See [Object Lock](https://www.backblaze.com/docs/cloud-storage-enable-object-lock-with-the-native-api) for more details on response structure.\
This field is omitted when the action is "hide" or "folder".

\n

The Replication Status for this file, if any. This will show either `PENDING`, `COMPLETED`, `FAILED`, or `REPLICA`. For details see [Cloud Replication](https://backblaze-prod.us.document360.io/docs/cloud-storage-create-a-cloud-replication-rule-with-the-native-api#check-replication-status). This field is omitted when the file is not part of a replication rule.

\n

When the file is encrypted with [Server-Side Encryption](https://www.backblaze.com/docs/cloud-storage-enable-server-side-encryption-with-the-native-api), the mode ("SSE-B2" or "SSE-C") and algorithm used to encrypt the data. If the file is not encrypted with Server-Side Encryption, then both mode and algorithm will be `null`. This field is omitted when the action is "hide" or "folder".

\n

\n

\n

\n

status

\n

code

\n

description

\n

\n

\n

\n

\n

400

\n

bad_bucket_id

\n

\n The requested bucket ID does not match an existing bucket.\n

\n

\n

\n

400

\n

bad_request

\n

\n The request had the wrong fields or illegal values.\n The message returned with the error will describe\n the problem.\n

\n

\n

\n

400

\n

custom_timestamp_invalid

\n

\n The request has an invalid custom upload timestamp.\n

\n

\n

\n

400

\n

custom_timestamp_not_allowed

\n

\n The account is not allowed to specify a custom upload timestamp.\n

\n

\n

\n

\n

| status | code | description |
|----|----|----|
| 401 | bad_auth_token | The auth token used is not valid. Call [b2_authorize_account](https://www.backblaze.com/apidocs/b2-authorize-account) again to either get a new one, or an error message describing the problem. |
| 401 | expired_auth_token | The auth token used has expired. Call [b2_authorize_account](https://www.backblaze.com/apidocs/b2-authorize-account) again to get a new one. |
| 401 | unauthorized | The auth token used is valid, but does not authorize this call with these parameters. The capabilities of an auth token are determined by the application key used with [b2_authorize_account](https://www.backblaze.com/apidocs/b2-authorize-account). |

\n

| status | code                   | description                             |
|--------|------------------------|-----------------------------------------|
| 415    | unsupported_media_type | The requested Content-Type is not valid |

\n