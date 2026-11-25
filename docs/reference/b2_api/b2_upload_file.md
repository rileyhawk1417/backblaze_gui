---
source: https://www.backblaze.com/apidocs/b2-upload-file
fetched: 2026-11-24
api: "B2 Native API (v4)"
---

### Uploads one file and returns its unique file ID

<div class="section infoBox" style="font-size:1.0625rem;word-break:break-word">

\n

<div class="title">

NOTE:

</div>

\n

<div class="content">

\n

If the request does not include SSE-C headers, Backblaze encrypts the uploaded file with SSE-B2 when the bucket is enabled. `X-Bz-Server-Side-Encryption: AES256` is optional because AES256 is the default.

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

### Request

The upload request is a POST. The file name and other parameters are in the request headers, and the file to be uploaded is the request body.

### URL Path

Use the [b2_get_upload_url](https://www.backblaze.com/apidocs/b2-get-upload-url) operation to get a URL you can use to upload files. The URL it returns will contain your bucket ID and the upload destination, and will look something like this:

`https://pod-000-1007-13.backblaze.com/b2api/v4/b2_upload_file/4a48fe8875c6214145260818/c001_v0001007_t0042`

The following HTTP headers must not be included in the b2_upload_file request:

- \n
- Content-Disposition
  \n
- Content-Encoding
  \n
- Content-Language
  \n
- Content-Location
  \n
- Content-Range
  \n
- Expires
  \n

The file name and file info must fit within a 7,000 byte limit. For files that are uploaded with Server-Side Encryption and/or to Object Lock-enabled buckets, the size limit is reduced to 2,048 bytes. See [Files](https://www.backblaze.com/docs/cloud-storage-file-information#http-header-size-limit) for further details about HTTP header size limit.

### Request HTTP Message Body Parameters

There are no JSON parameters allowed. The file to be uploaded is the message body and is not encoded in any way. It is not URL encoded. It is not MIME encoded.

<div class="section infoBox" style="font-size:1.0625rem;word-break:break-word">

<div class="title">

NOTE:

</div>

<div class="content">

You must set the `Content-Length` HTTP header when using either [b2_upload_file](https://www.backblaze.com/apidocs/b2-upload-file) or [b2_upload_part](https://www.backblaze.com/apidocs/b2-upload-part).

Chunked transfer encoding, which allows the `Content-Length` header to be omitted, is not supported.

</div>

</div>

\n

The MIME type of the content of the file, which will be returned in the `Content-Type` header when downloading the file. Use the Content-Type `b2/x-auto` to automatically set the stored `Content-Type` post upload. In the case where a file extension is absent or the lookup fails, the `Content-Type` is set to `application/octet-stream`. The `Content-Type` mappings can be perused [here](https://www.backblaze.com/docs/cloud-storage-b2-content-type-mappings).

\n

The number of bytes in the file being uploaded.

\

**Note**: Chunked transfer encoding, which allows the `Content-Length` header to be omitted, is not supported.

\

When sending the SHA1 checksum at the end, the `Content-Length` should be set to the size of the file plus the 40 bytes of hex checksum.

\n

The SHA1 checksum of the content of the file. B2 will check this when the file is uploaded, to make sure that the file arrived correctly. It will be returned in the `X-Bz-Content-Sha1` header when the file is downloaded.

\

You may optionally provide the SHA1 at the end of the upload. See the section on [Uploading](https://www.backblaze.com/docs/cloud-storage-upload-files-with-the-native-api).

\n

The \* part of the header name is replaced with the name of a custom field in the file information stored with the file, and the value is an arbitrary UTF-8 string, `percent-encoded`. The same info headers sent with the upload will be returned with the download. The header name is case insensitive. The custom field name (the `*` portion of the header name) is converted to lower case when it is stored and returned in the `fileInfo` object.

\n

<div class="section infoBox" style="font-size:1.0625rem; word-break: break-word; width: 100%;">

<div class="title">

</div>

<div class="content">

To enable the Custom Upload Timestamp feature on your account, please [contact support](https://www.backblaze.com/company/contact) and provide the start and end dates for your migration.

</div>

</div>

If this is present, B2 will use it as the value of the upload timestamp. The value should be a base 10 number that represents a UTC time when the original source file was uploaded. It is a base 10 number of milliseconds since midnight, January 1st, 1970 UTC. This fits in a 64-bit integer, such as the type long in Java, and so it can be passed directly into the Java call Date.setTime(long time). The value must not use a date that is set to a time in the future.

**Note:** The timestamp should not interfere with the bucket lifecycle rules.

For example, if the timestamp created during upload is older than the time specified in the `daysFromUploadingToHiding` lifecycle rules field, the upload will result in a `400` error. A conflict between the timestamp and a lifecycle rule, such as `daysFromHidingToDeleted`, may also result in a file being deleted as soon as it is uploaded.\n

If this is present, specifies the [Object Lock](https://www.backblaze.com/docs/cloud-storage-enable-object-lock-with-the-native-api) legal hold status for the file. Valid values for this header are `on` and `off`. Setting the value requires the `writeFileLegalHolds` capability and that the bucket is Object Lock-enabled.

\n

If this is present, specifies the [Object Lock](https://www.backblaze.com/docs/cloud-storage-enable-object-lock-with-the-native-api) retention mode for the file. Valid values for this header are governance and compliance. Setting the value requires the `writeFileRetentions` capability and that the bucket is Object Lock-enabled.

\

If this header is present, then a valid `X-Bz-File-Retention-Retain-Until-Timestamp` header must be present as well.

\n

If this is present, specifies a [Object Lock](https://www.backblaze.com/docs/cloud-storage-enable-object-lock-with-the-native-api) retention timestamp in the future, after which the intended Object Lock will expire. This header value must be specified as a base 10 number of milliseconds since midnight, January 1, 1970 UTC. Setting the value requires the `writeFileRetentions` capability and that the bucket is Object Lock-enabled.\
If this header is present, then a valid `X-Bz-File-Retention-Mode` header must be present as well.

\n

If this is present, B2 will encrypt the uploaded data before storing the file using [Server-Side Encryption with Backblaze-Managed Keys (SSE-B2)](https://www.backblaze.com/docs/cloud-storage-enable-server-side-encryption-with-the-native-api) with the algorithm specified in this header. Currently, the only supported value for this header is `AES256`.

\

This header must not be present if SSE-C headers (`X-Bz-Server-Side-Encryption-Customer-*`, see below) are included with this request, and vice versa.

\n

If this is present, B2 will encrypt the uploaded data before storing the file using [Server-Side Encryption with Customer-Managed Keys (SSE-C)](https://www.backblaze.com/docs/cloud-storage-enable-server-side-encryption-with-the-native-api#enable-and-manage-ssec) with the algorithm specified in this header. Currently, the only supported value for this header is `AES256`.

\n

If this is present, it specifies the base64-encoded encryption key for Backblaze B2 to use in encrypting data with [Server-Side Encryption with Customer-Managed Keys (SSE-C)](https://www.backblaze.com/docs/cloud-storage-enable-server-side-encryption-with-the-native-api#enable-and-manage-ssec). The value of the header is used to store the file and then is immediately discarded. The key must be appropriate for use with the algorithm specified in the `X-Bz-Server-Side-Encryption-Customer-Algorithm` header.

\n

The Object Lock retention settings for this file, if any.\
This field is filtered based on application key capabilities; the `readFileRetentions` capability is required to access the value. See [Object Lock](https://www.backblaze.com/docs/cloud-storage-enable-object-lock-with-the-native-api) for more details on response structure.\
This field is omitted when the action is "hide" or "folder".

\n

The Object Lock legal hold status for this file, if any. This field is filtered based on application key capabilities; the `readFileLegalHolds` capability is required to access the value. See [Object Lock](https://www.backblaze.com/docs/cloud-storage-enable-object-lock-with-the-native-api) for more details on response structure. This field is omitted when the action is "hide" or "folder".

\n

The Replication Status for this file, if any. This will show either `PENDING`, `COMPLETED`, `FAILED`, or `REPLICA` For details see [Cloud Replication](https://backblaze-prod.us.document360.io/docs/cloud-storage-create-a-cloud-replication-rule-with-the-native-api#check-replication-status). This field is omitted when the file is not part of a replication rule.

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

auth_token_limit

\n

\n The auth token is already being used. For more information, see <span data-herf="https://www.backblaze.com/docs/cloud-storage-upload-files-with-the-native-api#upload-in-parallel">Uploading in Parallel</span>.\n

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
| 401 | bad_auth_token | The auth token used is not valid. Call [b2_get_upload_url](https://www.backblaze.com/apidocs/b2-get-upload-url) again to get a new one. |
| 401 | expired_auth_token | The auth token used has expired. Call [b2_get_upload_url](https://www.backblaze.com/apidocs/b2-get-upload-url) again to get a new one. |
| 401 | unauthorized | The auth token used is valid, but does not authorize this call with these parameters. The capabilities of an auth token are determined by the application key used with [b2_authorize_account](https://www.backblaze.com/apidocs/b2-authorize-account). |

\n

| status | code         | description         |
|--------|--------------|---------------------|
| 403    | cap_exceeded | Usage cap exceeded. |

\n

| status | code               | description            |
|--------|--------------------|------------------------|
| 405    | method_not_allowed | Only POST is supported |

\n

| status | code            | description                                     |
|--------|-----------------|-------------------------------------------------|
| 408    | request_timeout | The service timed out reading the uploaded file |

\n

| status | code            | description                            |
|--------|-----------------|----------------------------------------|
| 411    | length_required | The `Content-Length` header is missing |

\n

| status | code                   | description                             |
|--------|------------------------|-----------------------------------------|
| 415    | unsupported_media_type | The requested Content-Type is not valid |

\n

| status | code | description |
|----|----|----|
| 503 | service_unavailable | Call [b2_get_upload_url](https://www.backblaze.com/apidocs/b2-get-upload-url) again to get a new auth token. |

\n