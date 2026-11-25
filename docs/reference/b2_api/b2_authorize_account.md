---
source: https://www.backblaze.com/apidocs/b2-authorize-account
fetched: 2026-11-24
api: "B2 Native API (v4)"
---

### Returns an authorization token

This operation returns an authorization token and base URL for subsequent API calls.

You can use either the master application key or a normal application key.

**NOTE**: The account ID can be used in place of the master application key ID.

You'll find the master application key in the [Backblaze web UI](https://secure.backblaze.com/user_signin.htm). When using the master application key, use your "master application key ID" and the "application key" you got from the site.

**Master Application Key**: This is the first key you have access to. It is available in the Backblaze web UI. This key has all capabilities, access to all buckets, and has no file prefix restrictions or expiration.

**Application Key(s) \[non-master\]**: These are other keys created by you that can be limited to a specific bucket, a bucket with a specific file prefix, or all buckets with a specific file prefix, have limited read/write access, and can be set to expire.

Normal application keys come from the [b2_create_key](https://www.backblaze.com/apidocs/b2-create-key) call. When using one of them, the "application key ID" and "application key" are returned after creating the key.

------------------------------------------------------------------------

### API Versions

#### v4 b2_authorize_account (April 24, 2025)

**Please note**: [Multi-Bucket Application Keys](https://www.backblaze.com/docs/cloud-storage-native-api-versions#multi-bucket-app-keys) are keys restricted to a specific group of buckets. These keys can only be used with a v4 b2_authorize_account request. An error will be returned if you use a Multi-Bucket Application Key with an earlier API version (v1, v2, or v3) of this operation.

**Compatibility note:** application keys with and without bucket restrictions created using v3 [b2_create_key](https://www.backblaze.com/apidocs/b2-create-key) will work with v4 b2_authorize_account. Application keys created using v4 [b2_create_key](https://www.backblaze.com/apidocs/b2-create-key) with no bucket restrictions will work with v3 b2_authorize_account.

The response structure has been updated in v4 to allow for the creation and use of Multi-Bucket Application Keys. The `bucketId`, `bucketName`, and `infoType` fields have been removed, and there is now an `allowed` field that encapsulates application key restriction terms such as `buckets`, `capabilities`, and `namePrefix`. Bucket-specific information, including the bucket `id` and `name` fields, is grouped within the `buckets` JSON object.

#### v3 b2_authorize_account (September 23, 2021)

#### v2 Return bucket name (Sept 13, 2018)

When using an application key with a bucket restriction, the name of the bucket is now returned.

\

For information on all API versions, view our [API changelog.](https://www.backblaze.com/docs/cloud-storage-native-api-versions)

\n

The smallest possible size of a part of a large file (except the last one). This is smaller than the `recommendedPartSize`. If you use it, you may find that it takes longer overall to upload a large file.

\n

| status | code | description |
|----|----|----|
| 400 | bad_bucket_id | The requested bucket ID does not match an existing bucket. |
| 400 | bad_request | The request had the wrong fields or illegal values. The message returned with the error will describe the problem. |

\n

| status | code | description |
|----|----|----|
| 401 | unauthorized | The `applicationKeyId` and/or the `applicationKey` are wrong. |
| 401 | unsupported | The `applicationKeyId` is valid, but cannot be used with this version of the B2 Native API. The message contains information about the problem. |

\n

| status | code | description |
|----|----|----|
| 403 | transaction_cap_exceeded | Transaction cap exceeded. Daily transaction caps apply to non-paying accounts. To view or adjust your caps, [sign in](https://secure.backblaze.com/user_signin.htm) to your B2 Cloud Storage account online and select the Caps & Alerts link in the B2 Cloud Storage section of the sidebar. |

\n