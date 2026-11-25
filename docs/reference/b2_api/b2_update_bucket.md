---
source: https://www.backblaze.com/apidocs/b2-update-bucket
fetched: 2026-11-24
api: "B2 Native API (v4)"
---

<div>

### Modifies bucket properties

Update the bucketType, bucket info, lifecycle rules, CORS rules, default server-side encryption settings, or default Object Lock retention settings of an existing bucket. Can be used to allow everyone to download the contents of the bucket without providing any authorization, or to prevent anyone from downloading the contents of the bucket without providing a bucket auth token.

<div class="section warningBox" style="font-size:1.0625rem; word-break: break-word;">

<div class="title">

Warning

</div>

<div class="content">

Do not include Protected Health Information (PHI) or Personally Identifiable Information (PII) in bucket names; object, file, or folder names; or other metadata. This metadata is not encrypted in a way that meets Health Insurance Portability and Accountability Act (HIPAA) protection requirements for PHI/PII data, and it is not generally encrypted in client-side encryption architectures.

</div>

</div>

### **Note:** Use This API Exclusively for Lifecycle Rule Management

If you use the S3 Compatible API to manage lifecycle rules, do not modify lifecycle rules through other interfaces:

- **B2 Web Console:** You can view lifecycle rules in the web console, but do not use it to create, update, or delete rules.
- **B2 Native API (b2_update_bucket):** Do not include the lifecycleRules parameter when calling b2_update_bucket. To update other bucket settings without affecting lifecycle rules, omit the lifecycleRules field entirely—this indicates "no changes" to the existing lifecycle configuration.

Modifying lifecycle rules through the web console or B2 Native API regenerates the rule IDs. If you track lifecycle rules by their ID values or need IDs to remain stable, use only this API to manage lifecycle rules.

### API Versions

#### v2: Consistent file structures (Sept 13, 2018)

Now returns `action` ("start"), `contentLength` (0), and `contentSha1` ("none").

#### v1: Application keys (July 26, 2018)

Incompatible change: After calling [b2_authorize_account](https://www.backblaze.com/apidocs/b2-authorize-account) with an application key that does not have the right permissions, this call will return a 401 Unauthorized.

#### v1: Original release (September 22, 2015)

\

For information on all API versions, view our [API changelog.](https://www.backblaze.com/docs/cloud-storage-native-api-versions)

</div>

\n

An account authorization token, obtained from [b2_authorize_account](https://www.backblaze.com/apidocs/b2-authorize-account). The token must have the `writeBuckets` capability.

\n

User-defined information to be stored with the bucket: a JSON object mapping names to values. See [Buckets](https://backblaze-prod.us.document360.io/docs/cloud-storage-buckets).

If specified, the existing bucket info will be replaced with the new info. If not specified, the setting will remain unchanged.

`Cache-Control` policies can be set here on a global level for all the files in the bucket.

\n

The default Object Lock retention settings for this bucket. See [Object Lock](https://www.backblaze.com/docs/cloud-storage-enable-object-lock-with-the-native-api) for an overview and the parameter structure.

If specified, the existing default bucket retention settings will be replaced with the new settings. If not specified, the setting will remain unchanged. Setting the value requires the `writeBucketRetentions` capability and that the bucket is Object Lock-enabled.

\n

The default server-side encryption settings for new files uploaded to this bucket. If this field is omitted, the current setting remains unchanged. If `mode` is explicitly set to `null`, the request is accepted and the bucket's effective default is reset to SSE-B2 with AES256. Encryption is not disabled. Explicitly setting or resetting this field requires `writeBucketEncryption`.

\n

If present, the Boolean value specifies whether the bucket has [Object Lock](https://www.backblaze.com/docs/cloud-storage-enable-object-lock-with-the-native-api) enabled. Once Object Lock is enabled on a bucket, it cannot be disabled.

A value of `true` will be accepted if you have writeBucketRetentions capability. But you cannot enable Object Lock on a restricted bucket (e.g. share buckets, snapshot) or on a bucket that contains source replication configuration.

A value of false will only be accepted if the bucket does not have Object Lock enabled.

After enabling Object Lock on a bucket containing files with metadata over the lower 2,048 [byte limit](https://backblaze-prod.us.document360.io/docs/cloud-storage-file-information#http-header-size-limit), API requests to [b2_update_file_retention](https://backblaze-prod.us.document360.io/apidocs/b2-update-file-retention) and [b2_update_file_legal_hold](https://backblaze-prod.us.document360.io/apidocs/b2-update-file-legal-hold) will be rejected. This is because setting file retention or legal hold on a file adds additional headers when the file is downloaded, for example, with [b2_download_file_by_name](https://backblaze-prod.us.document360.io/apidocs/b2-download-file-by-name). In such cases, you can use [b2_copy_file](https://backblaze-prod.us.document360.io/apidocs/b2-copy-file) with a `REPLACE metadataDirective` to copy the file, give it less metadata, and also specify the `fileRetention` and `legalHold` parameters. The original file can then be deleted with [b2_delete_file_version](https://backblaze-prod.us.document360.io/apidocs/b2-delete-file-version).

\n

The configuration to create a Replication Rule. See [Cloud Replication Rules](https://www.backblaze.com/docs/cloud-storage-create-a-cloud-replication-rule-with-the-native-api). At least one of the `asReplicationSource` or `asReplicationDestination` parameters is required, but they can also both be present.

**NOTE:** The first time that you configure Cloud Replication, complete the following tasks to ensure that you have the correct permission:

1.  Verify your email address.
2.  Have a payment history on file or make a payment.

\n

One of: `allPublic`, `allPrivate`, `restricted`, `snapshot`, `shared`, or other values added in the future. `allPublic` means that anybody can download the files is the bucket; `allPrivate` means that you need an authorization token to download them; `snapshot` means that it's a private bucket containing snapshots created in the Backblaze web UI.

\n

The Object Lock configuration for this bucket. This field is filtered based on application key capabilities; `readBucketRetentions` capability is required to access the value. See [Object Lock](https://www.backblaze.com/docs/cloud-storage-enable-object-lock-with-the-native-api) for more details on response structure.

\n

The default bucket [Server-Side Encryption](https://www.backblaze.com/docs/cloud-storage-enable-server-side-encryption-with-the-native-api) settings for new files uploaded to this bucket. This field is filtered based on application key capabilities; `readBucketEncryption` capability is required to access the value. See [Server-Side Encryption](https://www.backblaze.com/docs/cloud-storage-enable-server-side-encryption-with-the-native-api) for more details on response structure.

\n

A counter that is updated every time the bucket is modified, and can be used with the `ifRevisionIs` parameter to [b2_update_bucket](https://backblaze-prod.us.document360.io/apidocs/b2-update-bucket) to prevent colliding, simultaneous updates.

\n

When present and set to `s3`, the bucket can be accessed through the [S3 Compatible API](https://backblaze-prod.us.document360.io/apidocs/introduction-to-the-s3-compatible-api).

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

file_lock_conflict

\n

\n This operation is not allowed because [Object Lock](https://www.backblaze.com/docs/cloud-storage-enable-object-lock-with-the-native-api) is enabled on the bucket.\n

\n

\n

\n

400

\n

restricted_bucket_conflict

\n

\n This operation is not allowed because the bucket is restricted.\n

\n

\n

\n

400

\n

source_replication_conflict

\n

\n This operation is not allowed because [source replication configuration](https://www.backblaze.com/docs/cloud-storage-create-a-cloud-replication-rule-with-the-native-api) is present on the bucket.\n

\n

\n

\n

\n

| status | code | description |
|----|----|----|
| 401 | bad_auth_token | The auth token used is not valid. Call [b2_authorize_account](https://www.backblaze.com/apidocs/b2-authorize-account) again to either get a new one, or an error message describing the problem. |
| 401 | email_not_verified | A valid email address is required to use Cloud Replication. Please verify your email address. [Contact customer support](https://www.backblaze.com/computer-backup/docs/contact-the-support-team) if you have questions. |
| 401 | expired_auth_token | The auth token used has expired. Call [b2_authorize_account](https://www.backblaze.com/apidocs/b2-authorize-account) again to get a new one. |
| 401 | no_payment_history | A payment history is required to use Cloud Replication. Please make a payment before configuring Cloud Replication. [Contact customer support](https://www.backblaze.com/computer-backup/docs/contact-the-support-team) if you have questions. |
| 401 | unauthorized | The auth token used is valid, but does not authorize this call with these parameters. The capabilities of an auth token are determined by the application key used with [b2_authorize_account](https://www.backblaze.com/apidocs/b2-authorize-account). |

\n

| status | code | description |
|----|----|----|
| 403 | transaction_cap_exceeded | Transaction cap exceeded. Daily transaction caps apply to non-paying accounts. To view or adjust your caps, [sign in](https://secure.backblaze.com/user_signin.htm) to your B2 Cloud Storage account online and select the Caps & Alerts link in the B2 Cloud Storage section of the sidebar. |

\n

| status | code     | description                     |
|--------|----------|---------------------------------|
| 409    | conflict | The `ifRevisionIs` test failed. |

\n