---
source: https://www.backblaze.com/apidocs/b2-create-key
fetched: 2026-11-24
api: "B2 Native API (v4)"
---

### Creates a new [application key](https://backblaze-prod.us.document360.io/docs/cloud-storage-application-keys)

There is a limit of 100 million key creations per account.

### NOTE:

This API endpoint can be called using a `GET` request by converting the parameters in the request body to query parameters.

\n

------------------------------------------------------------------------

### API Versions

#### v4 b2_create_key (April 24, 2025)

**Please note:** to allow for the creation of [Multi-Bucket Application Keys](https://www.backblaze.com/docs/cloud-storage-native-api-versions#multi-bucket-app-keys) v4 b2_create_key now includes the `bucketIds` field in the request and response. The `bucketId` field has been removed in the request and response.

\

For information on all API versions, view our [API changelog.](https://www.backblaze.com/docs/cloud-storage-native-api-versions)

\n

An account authorization token, obtained from [b2_authorize_account](https://www.backblaze.com/apidocs/b2-authorize-account). The token must have the `writeKeys` capability.

\n

When provided, the key will expire after the given number of seconds, and will have `expirationTimestamp` set. Value must be a positive integer, and must be less than 1000 days (in seconds).

\n

When provided, this parameter limits access to files with names starting with the specified prefix. By default, the restriction is applied to all buckets unless a `bucketId` is included in the request.

\n

list of strings, each one naming a capability the key has. This list could include: `listKeys`, `writeKeys`, `deleteKeys`, `listAllBucketNames`, `listBuckets`, `readBuckets`, `writeBuckets`, `deleteBuckets`, `readBucketRetentions`, `writeBucketNotifications`, `writeBucketRetentions`, `readBucketEncryption`, `writeBucketEncryption`, `listFiles`, `readFiles`, `shareFiles`, `writeFiles`, `deleteFiles`, `readFileLegalHolds`, `writeFileLegalHolds`, `readFileRetentions`, `writeFileRetentions`, `bypassGovernance`, `readBucketNotifications`, `readBucketReplications`, `writeBucketReplications`, `readBucketLogging`, and `writeBucketLogging`.

\n

| status | code | description |
|----|----|----|
| 400 | bad_bucket_id | The requested bucket ID does not match an existing bucket. |
| 400 | bad_request | The request had the wrong fields or illegal values. The message returned with the error will describe the problem. |

\n

status

code

description

401

bad_auth_token

The auth token used is not valid. Call [b2_authorize_account](https://www.backblaze.com/apidocs/b2-authorize-account) again to either get a new one, or an error message describing the problem.

401

expired_auth_token

The auth token used has expired. Call [b2_authorize_account](https://www.backblaze.com/apidocs/b2-authorize-account) again to get a new one.

401

unauthorized

The auth token used is valid, but does not authorize this call with these parameters. The capabilities of an auth token are determined by the application key used with [b2_authorize_account](https://www.backblaze.com/apidocs/b2-authorize-account).

\n

| status | code | description |
|----|----|----|
| 403 | transaction_cap_exceeded | Transaction cap exceeded. Daily transaction caps apply to non-paying accounts. To view or adjust your caps, [sign in](https://secure.backblaze.com/user_signin.htm) to your B2 Cloud Storage account online and select the Caps & Alerts link in the B2 Cloud Storage section of the sidebar. |

\n