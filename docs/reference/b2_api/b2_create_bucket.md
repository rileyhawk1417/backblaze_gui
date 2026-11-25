---
source: https://www.backblaze.com/apidocs/b2-create-bucket
fetched: 2026-11-24
api: "B2 Native API (v4)"
---

<div>

### Creates a new bucket

A bucket belongs to the account used to create it.

Buckets can be named. The name must be globally unique. No account can use a bucket with the same name. Buckets are assigned a unique bucketId which is used when uploading, downloading, or deleting files. There is a limit of 100 buckets per account. [Contact our Sales team](https://www.backblaze.com/b2/contact-sales.html) if you need more than 100 buckets.

\

<div class="section warningBox" style="font-size:1.0625rem; word-break: break-word;">

<div class="title">

Warning

</div>

<div class="content">

Do not include Protected Health Information (PHI) or Personally Identifiable Information (PII) in bucket names; object, file, or folder names; or other metadata. This metadata is not encrypted in a way that meets Health Insurance Portability and Accountability Act (HIPAA) protection requirements for PHI/PII data, and it is not generally encrypted in client-side encryption architectures.

</div>

</div>

------------------------------------------------------------------------

### NOTE:

This API endpoint can be called using a `GET` request by converting the parameters in the request body to query parameters.

</div>

\n

An account authorization token, obtained from [b2_authorize_account](https://www.backblaze.com/apidocs/b2-authorize-account). The token must have the `writeBuckets` capability.

\n

User-defined information to be stored with the bucket as a JSON object mapping names to values. Each key is converted to lower case. [See Buckets](https://www.backblaze.com/docs/cloud-storage-buckets). `Cache-Control` policies can be set here on a global level for all the files in the bucket.

\n

If present, the boolean value specifies whether bucket is [Object Lock-enabled](https://backblaze-prod.us.document360.io/docs/cloud-storage-enable-object-lock-with-the-native-api). The default value is `false`. Setting the value to `true` requires the `writeBucketRetentions` capability.

\n

The configuration to create a Replication Rule. See [Cloud Replication Rules](https://www.backblaze.com/docs/cloud-storage-create-a-cloud-replication-rule-with-the-native-api). At least one of the `asReplicationSource` or `asReplicationDestination` parameters is required, but they can also both be present.

**NOTE:** The first time that you configure Cloud Replication, complete the following tasks to ensure that you have the correct permission:

1.  Verify your email address.
2.  Have a payment history on file or make a payment.

\n

The default server-side encryption settings for new files uploaded to this bucket. If this field is omitted, the bucket uses SSE-B2 with AES256. Automatic SSE-B2 does not require the `writeBucketEncryption` capability. Explicitly specifying this field requires `writeBucketEncryption`. An unencrypted default is not supported.

\n

One of: `allPublic`, `allPrivate`, `restricted`, `snapshot`, `shared`, or other values added in the future. `allPublic` means that anybody can download the files is the bucket; `allPrivate` means that you need an authorization token to download them; `snapshot` means that it's a private bucket containing snapshots created in the Backblaze web UI.

\n

The Object Lock configuration for this bucket. This field is filtered based on application key capabilities; `readBucketRetentions` capability is required to access the value. See [Object Lock](https://www.backblaze.com/docs/cloud-storage-enable-object-lock-with-the-native-api) for more details on response structure.

\n

The default bucket [Server-Side Encryption](https://backblaze-prod.us.document360.io/docs/cloud-storage-enable-server-side-encryption-with-the-native-api) settings for new files uploaded to this bucket. This field is filtered based on application key capabilities; `readBucketEncryption` capability is required to access the value. See [Server-Side Encryption](https://backblaze-prod.us.document360.io/docs/cloud-storage-enable-server-side-encryption-with-the-native-api) for more details on response structure.

\n

A counter that is updated every time the bucket is modified, and can be used with the `ifRevisionIs` parameter to [b2_update_bucket](https://backblaze-prod.us.document360.io/bb-api/apidocs/b2-update-bucket) to prevent colliding, simultaneous updates.

\n

When present and set to `s3`, the bucket can be accessed through the

S3 Compatible API.

\n

| status | code | description |
|----|----|----|
| 400 | bad_bucket_id | The requested bucket ID does not match an existing bucket. |
| 400 | bad_request | The request had the wrong fields or illegal values. The message returned with the error will describe the problem. |
| 400 | too_many_buckets | The account is already at the maximum bucket count. |
| 400 | duplicate_bucket_name | Bucket name is already in use. |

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

| status | code | description |
|----|----|----|
| 503 | service_unavailable | The service is currently unavailable. Please retry with exponential backoff if needed. |

\n