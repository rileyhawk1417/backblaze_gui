---
source: https://www.backblaze.com/apidocs/b2-copy-file
fetched: 2026-11-24
api: "B2 Native API (v4)"
---

<div>

### Copies an entire file

<div class="section infoBox" style="font-size:1.0625rem;word-break:break-word">

\n

<div class="title">

NOTE:

</div>

\n

<div class="content">

\n

If `destinationServerSideEncryption` is omitted, Backblaze encrypts the destination file with SSE-B2 when the destination bucket is enabled. The source object's encryption state does not disable encryption for the destination.

\n

For more information, see [Server-Side Encryption](https://www.backblaze.com/docs/cloud-storage-server-side-encryption).

\n

</div>

\n

</div>

When calling [b2_copy_file](https://www.backblaze.com/apidocs/b2-copy-file), by default the entire source file will be copied to the destination. If you wish, you may supply a range param to only copy a portion of the source file over. Note that the resulting file must be less than 5GB. If you wish to create a file larger than 5GB, you must do it in parts with [b2_copy_part](https://www.backblaze.com/apidocs/b2-copy-part). See [Large Files](https://www.backblaze.com/docs/cloud-storage-upload-files-with-the-native-api) for more info.

If copying between two buckets, note that they must belong to the same account.

\

<div class="section warningBox" style="font-size:1.0625rem; word-break: break-word;">

<div class="title">

Warning

</div>

<div class="content">

Do not include Protected Health Information (PHI) or Personally Identifiable Information (PII) in bucket names; object, file, or folder names; or other metadata. This metadata is not encrypted in a way that meets Health Insurance Portability and Accountability Act (HIPAA) protection requirements for PHI/PII data, and it is not generally encrypted in client-side encryption architectures.

</div>

</div>

### File Metadata

When copying files, you have the option to either copy the source file's metadata over to the new file, OR generate new metadata (but not both). Use the metadataDirective to indicate which strategy you wish to use:

\

- \n
- `COPY` will set the new file's metadata to be equal to the source file's metadata.
  \n
- `REPLACE` will ignore the source file's metadata, and set what you provide.
  \n

Note that a 400 will be returned in the following two scenarios:

\

- \n
- The `metadataDirective` is `COPY` and `contentType` is set to a non-null value.
  \n
- The `metadataDirective` is `REPLACE` and `contentType` is not set, or is `null`.
  \n

------------------------------------------------------------------------

### NOTE:

This API endpoint can be called using a `GET` request by converting the parameters in the request body to query parameters.

</div>

\n

An account authorization token, obtained from [b2_authorize_account](https://www.backblaze.com/apidocs/b2-authorize-account). The token must have the `writeFiles` capability and the `readFiles` capability if the bucket is private.

\n

The strategy for how to populate metadata for the new file. If `COPY` is the indicated strategy, then supplying the `contentType` or `fileInfo` param is an error.

\n

Must only be supplied if the `metadataDirective` is `REPLACE`. The MIME type of the content of the file, which will be returned in the `Content-Type` header when downloading the file. Use the `Content-Type b2/x-auto` to automatically set the stored `Content-Type` post upload. In the case where a file extension is absent or the lookup fails, the `Content-Type` is set to `application/octet-stream`. The `Content-Type` mappings can be perused [here](https://www.backblaze.com/docs/cloud-storage-b2-content-type-mappings).

\n

Must only be supplied if the `metadataDirective` is `REPLACE`. This field stores the metadata that will be stored with the file. It follows the same rules that are applied to [b2_upload_file](https://backblaze-prod.us.document360.io/apidocs/b2-upload-file).

\n

If present, specifies the Object Lock retention settings for the new file. Setting the value requires the `writeFileRetentions` capability and that the destination bucket is Object Lock-enabled. See [Object Lock](https://www.backblaze.com/docs/cloud-storage-enable-object-lock-with-the-native-api) for details.

\n

If present, specifies the Object Lock legal hold status for the new file. Setting the value requires the `writeFileLegalHolds` capability and that the destination bucket is Object Lock-enabled. [Object Lock](https://www.backblaze.com/docs/cloud-storage-enable-object-lock-with-the-native-api) for details.

\n

The Object Lock retention settings for this file, if any. This field is filtered based on application key capabilities; the `readFileRetentions` capability is required to access the value. See [Object Lock](https://www.backblaze.com/docs/cloud-storage-enable-object-lock-with-the-native-api) for more details on response structure. This field is omitted when the action is "hide" or "folder".

\n

The Object Lock legal hold status for this file, if any. This field is filtered based on application key capabilities; the `readFileLegalHolds` capability is required to access the value. See [Object Lock](https://www.backblaze.com/docs/cloud-storage-enable-object-lock-with-the-native-api) for more details on response structure. This field is omitted when the action is "hide" or "folder".

\n

The Replication Status for this file, if any. This will show either `PENDING`, `COMPLETED`, `FAILED`, or `REPLICA` For details see [Cloud Replication](https://backblaze-prod.us.document360.io/docs/cloud-storage-create-a-cloud-replication-rule-with-the-native-api#check-replication-status). This field is omitted when the file is not part of a replication rule.

\n

When the file is encrypted with [Server-Side Encryption](https://backblaze-prod.us.document360.io/docs/cloud-storage-enable-server-side-encryption-with-the-native-api), the mode ("SSE-B2" or "SSE-C") and algorithm used to encrypt the data. If the file is not encrypted with Server-Side Encryption, then both mode and algorithm will be `null`. This field is omitted when the action is "hide" or "folder".

\n

| status | code | description |
|----|----|----|
| 400 | bad_bucket_id | The requested bucket ID does not match an existing bucket. |
| 400 | bad_request | The request had the wrong fields or illegal values. The message returned with the error will describe the problem. |
| 400 | source_too_large | The source file being copied is too large. |

\n

| status | code | description |
|----|----|----|
| 401 | bad_auth_token | The auth token used is not valid. Call [b2_authorize_account](https://www.backblaze.com/apidocs/b2-authorize-account) again to either get a new one, or an error message describing the problem. |
| 401 | expired_auth_token | The auth token used has expired. Call [b2_authorize_account](https://www.backblaze.com/apidocs/b2-authorize-account) again to get a new one. |
| 401 | unauthorized | The auth token used is valid, but does not authorize this call with these parameters. The capabilities of an auth token are determined by the application key used with [b2_authorize_account](https://www.backblaze.com/apidocs/b2-authorize-account). |

\n

| status | code | description |
|----|----|----|
| 403 | access_denied | The provided customer-managed encryption key is wrong. |
| 403 | transaction_cap_exceeded | Transaction cap exceeded. Daily transaction caps apply to non-paying accounts. To view or adjust your caps, [sign in](https://secure.backblaze.com/user_signin.htm) to your B2 Cloud Storage account online and select the Caps & Alerts link in the B2 Cloud Storage section of the sidebar. |

\n

| status | code      | description                      |
|--------|-----------|----------------------------------|
| 404    | not_found | File is not in B2 Cloud Storage. |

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

405

\n

method_not_allowed

\n

method not allowed: \<HTTP METHOD\>

\n

\n

\n

| status | code            | description                                     |
|--------|-----------------|-------------------------------------------------|
| 408    | request_timeout | The service timed out reading the uploaded file |

\n

| status | code | description |
|----|----|----|
| 416 | range_not_satisfiable | The Range header in the request is valid but cannot be satisfied for the file. |

\n