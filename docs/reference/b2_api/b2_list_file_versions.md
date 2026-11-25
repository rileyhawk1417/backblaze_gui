---
source: https://www.backblaze.com/apidocs/b2-list-file-versions
fetched: 2026-11-24
api: "B2 Native API (v4)"
---

<div>

### NOTE:

This API request is now being described as a `GET` request and not a `POST` request, as was the case in previous versions of our documentation.

We made this update because we believe that an API call that retrieves data and does not alter state is more accurately represented as a GET request.

You may still make a POST request to this endpoint by simply submitting a JSON-formatted request body containing the parameters, with `Content-Type` set to `application/json`.

------------------------------------------------------------------------

\n

### NOTE:

\n

#### Managing Versioned Objects

While versioning provides valuable protection against accidental deletions and overwrites, uploading millions of versions of the same object into a bucket may significantly degrade performance of object deletion and listing operations, increase the rate of HTTP 503 (Service Unavailable) responses, and will eventually result in your account being blocked from further uploads.

To avoid this, configure lifecycle rules to automatically expire old versions after a specified number of days or limit the number of retained versions per object. If you suspect your account has been affected, <a href="https://www.backblaze.com/company/contact" target="_self" translate="no">contact Backblaze support</a> for assistance.

\n

------------------------------------------------------------------------

\n

### Lists all versions of all files contained in one bucket

Lists file versions in a bucket in alphabetical order by file name, and by reverse of date/time uploaded for versions of files with the same name.

This call returns at most 1000 file names per transaction, but it can be called repeatedly to scan through all of the file names in a bucket. Each time you call, it returns a "nextFileName" and "nextFileId" that can be used as the starting point for the next call.

This call supports the same options for matching a file name prefix and for grouping files into folders as [b2_list_file_names](https://www.backblaze.com/apidocs/b2-list-file-names). See that page for more details.

The application key you authorized with may restrict access to some files. See [b2_list_file_names](https://www.backblaze.com/apidocs/b2-list-file-names) for details.

------------------------------------------------------------------------

### API Versions

#### v2: Object Lock (May 11, 2021)

Now returns fileRetention and legalHold.

#### v2: Server-Side Encryption (March 5, 2021)

Now returns `serverSideEncryption`.

#### v2: Remove application key workaround (Sept 13, 2018)

Listing file names will always return all of the file names you ask for. If your application key has a file name prefix restriction, and you ask for files outside that prefix, the call is unauthorized.

Now returns `accountId` and `bucketId`. Does not return size any more; use `contentLength` instead.

#### v1: Workaround for existing applications and application keys (August 9, 2018)

When using an application key with a file name prefix restriction, a request to list files will be filtered to show only files allowed by the application key.

#### 1: Original release (September 22, 2015)

Original release.

\

For information on all API versions, view our [API changelog.](https://www.backblaze.com/docs/cloud-storage-native-api-versions)

</div>

\n

An account authorization token, obtained from [b2_authorize_account](https://www.backblaze.com/apidocs/b2-authorize-account). The token must have the `listFiles` capability.

\n

The maximum number of files to return from this call. The default value is 100, and the maximum is 10000. Passing in 0 means to use the default of 100.

\

NOTE: [b2_list_file_versions](https://www.backblaze.com/apidocs/b2-list-file-versions) is a Class C transaction (see [Pricing](https://www.backblaze.com/b2/cloud-storage-pricing.html)). The maximum number of files returned per transaction is 1000. If you set `maxFileCount` to more than 1000 and more than 1000 are returned, the call counts as multiple transactions, as if you had made requests in a loop asking for 1000 at a time. For example: if you set `maxFileCount` to 10000 and 3123 items are returned, it counts as 4 Class C transactions.

\n

The Object Lock retention settings for this file, if any. This field is filtered based on application key capabilities; the `readFileRetentions` capability is required to access the value. See [Object Lock](https://www.backblaze.com/docs/cloud-storage-enable-object-lock-with-the-native-api) for more details on response structure. This field is omitted when the action is "hide" or "folder".

\n

The Object Lock legal hold status for this file, if any. This field is filtered based on application key capabilities; the `readFileLegalHolds` capability is required to access the value. See [Object Lock](https://www.backblaze.com/docs/cloud-storage-enable-object-lock-with-the-native-api) for more details on response structure. This field is omitted when the action is "hide" or "folder".

\n

The Replication Status for this file, if any. This will show either `PENDING`, `COMPLETED`, `FAILED`, or `REPLICA` For details see [Cloud Replication](https://backblaze-prod.us.document360.io/docs/cloud-storage-create-a-cloud-replication-rule-with-the-native-api#check-replication-status)

\

This field is omitted when the file is not part of a replication rule.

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

invalid_bucket_id

\n

\n Invalid bucketId: `<bucketId>`\n

\n

\n

\n

400

\n

out_of_range

\n

\n maxFileCount out of range: `<maxFileCount>`\n

\n

\n

\n

400

\n

invalid_file_id

\n

\n Invalid startFileId: `<startFileId>`\n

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

| status | code | description |
|----|----|----|
| 403 | transaction_cap_exceeded | Transaction cap exceeded. Daily transaction caps apply to non-paying accounts. To view or adjust your caps, [sign in](https://secure.backblaze.com/user_signin.htm) to your B2 Cloud Storage account online and select the Caps & Alerts link in the B2 Cloud Storage section of the sidebar. |

\n

| status | code                | description                                  |
|--------|---------------------|----------------------------------------------|
| 503    | service_unavailable | Timed out while iterating and skipping files |

\n