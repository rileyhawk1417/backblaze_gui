---
source: https://www.backblaze.com/apidocs/b2-upload-part
fetched: 2026-11-24
api: "B2 Native API (v4)"
---

<div>

### Uploads one part of a large file to B2, using an file ID obtained from [b2_start_large_file](https://www.backblaze.com/apidocs/b2-start-large-file)

<div class="section infoBox" style="font-size:1.0625rem;word-break:break-word">

\n

<div class="title">

NOTE:

</div>

\n

<div class="content">

\n

The part inherits the encryption selected by `b2_start_large_file`. No additional SSE-B2 parameter is required.

\n

For more information, see [Server-Side Encryption](https://www.backblaze.com/docs/cloud-storage-server-side-encryption).

\n

</div>

\n

</div>

Once all of the parts are uploaded, use [b2_finish_large_file](https://www.backblaze.com/apidocs/b2-finish-large-file) to make the file available for use.

If you upload the same part number for the same file more than once, both uploads will succeed, and the second upload will overwrite the first.

### Request

The upload request is a POST. The file name and other parameters are in the request headers, and the file to be uploaded is the request body.

Use the [b2_get_upload_part_url](https://www.backblaze.com/apidocs/b2-get-upload-part-url) operation to get a URL you can use to upload files. The URL it returns will contain your bucket ID and the upload destination, and will look something like this:

`https://pod-000-1016-09.backblaze.com/b2api/v4/b2_upload_part/4_ze73ede9c9c8412db49f60715_f200b4e93fbae6252_d20150824_m224353_c900_v8881000_t0001/0037`

Some errors returned mean that you must call [b2_get_upload_url](https://www.backblaze.com/apidocs/b2-get-upload-url) again to get a new upload URL and authorization token. See [Uploading](https://www.backblaze.com/docs/cloud-storage-upload-files-with-the-native-api) for details.

\n

<div class="section infoBox" style="font-size:1.0625rem;word-break:break-word">

<div class="content">

You must set the `Content-Length` HTTP header when using either [b2_upload_file](https://www.backblaze.com/apidocs/b2-upload-file) or [b2_upload_part](https://www.backblaze.com/apidocs/b2-upload-part).

Chunked transfer encoding, which allows the `Content-Length` header to be omitted, is not supported.

</div>

</div>

------------------------------------------------------------------------

### API Versions

#### v1: Add uploadTimestamp field (August 30, 2018)

The response now includes the same `uploadTimestamp` field returned by [b2_list_buckets](https://backblaze-prod.us.document360.io/apidocs/b2-list-buckets).

#### v1: Application keys (July 26, 2018)

Incompatible change: After calling [b2_authorize_account](https://www.backblaze.com/apidocs/b2-authorize-account) with an application key that does not have the right permissions, this call will return a 401 Unauthorized.

#### v1: Original release (September 22, 2015)

\

For information on all API versions, view our [API changelog.](https://www.backblaze.com/docs/cloud-storage-native-api-versions)

</div>

\n

The number of bytes in the file being uploaded.

\

**Note**: Chunked transfer encoding, which allows the `Content-Length` header to be omitted, is not supported.

\

When sending the SHA1 checksum at the end, the `Content-Length` should be set to the size of the file plus the 40 bytes of hex checksum.

\n

This header is required if [b2_start_large_file](https://www.backblaze.com/apidocs/b2-start-large-file) was called with parameters specifying [Server-Side Encryption with Customer-Managed Keys (SSE-C)](https://www.backblaze.com/docs/cloud-storage-enable-server-side-encryption-with-the-native-api#enable-and-manage-ssec), in which case its value must match the `serverSideEncryption` `algorithm` requested via [b2_start_large_file](https://www.backblaze.com/apidocs/b2-start-large-file).

\n

This header is required if [b2_start_large_file](https://www.backblaze.com/apidocs/b2-start-large-file) was called with parameters specifying [Server-Side Encryption with Customer-Managed Keys (SSE-C)](https://www.backblaze.com/docs/cloud-storage-enable-server-side-encryption-with-the-native-api#enable-and-manage-ssec), in which case its value must match the `serverSideEncryption` `customerKeyMd5` requested via [b2_start_large_file](https://www.backblaze.com/apidocs/b2-start-large-file).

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

\n The auth token is already being used. For more information, see [Uploading in Parallel](https://www.backblaze.com/docs/cloud-storage-upload-files-with-the-native-api#upload-in-parallel).\n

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

bad_bucket_id

\n

\n The requested bucket ID does not match an existing bucket.\n

\n

\n

\n

\n

| status | code | description |
|----|----|----|
| 401 | bad_auth_token | The auth token used has expired. Call [b2_get_upload_part_url](https://www.backblaze.com/apidocs/b2-get-upload-part-url) again to get a new one. |
| 401 | expired_auth_token | The auth token used has expired. Call [b2_get_upload_part_url](https://www.backblaze.com/apidocs/b2-get-upload-part-url) again to get a new one. |
| 401 | unauthorized | The auth token used is valid, but does not authorize this call with these parameters. The capabilities of an auth token are determined by the application key used with [b2_authorize_account](https://www.backblaze.com/apidocs/b2-authorize-account). |

\n

| status | code               | description            |
|--------|--------------------|------------------------|
| 405    | method_not_allowed | only POST is supported |

\n

| status | code            | description                                     |
|--------|-----------------|-------------------------------------------------|
| 408    | request_timeout | The service timed out reading the uploaded file |

\n

| status | code            | description                            |
|--------|-----------------|----------------------------------------|
| 411    | length_required | The `Content-Length` header is missing |

\n

| status | code | description |
|----|----|----|
| 503 | service_unavailable | Call [b2_get_upload_part_url](https://www.backblaze.com/apidocs/b2-get-upload-part-url) again to get a new auth token. |

\n