---
source: https://www.backblaze.com/apidocs/b2-list-file-names
fetched: 2026-11-24
api: "B2 Native API (v4)"
---

<div>

\n

### NOTE:

\n

This API request is now being described as a `GET` request and not a `POST` request, as was the case in previous versions of our documentation.

\n

We made this update because we believe that an API call that retrieves data and does not alter state is more accurately represented as a GET request.

\n

You may still make a POST request to this endpoint by simply submitting a JSON-formatted request body containing the parameters, with `Content-Type` set to `application/json`.

\n

------------------------------------------------------------------------

\n

### Lists the names of all files in a bucket, starting at a given name

\n

This call returns at most 10,000 file names per transaction, but it can be called repeatedly to scan through all of the file names in a bucket. Each time you call, it returns a "nextFileName" that can be used as the starting point for the next call.

\n

**Please note**: billing is per 1000 files/versions returned. For example, if 10,000 file names are requested and returned, you will be billed for 10 API calls.

\n

There may be many file versions for the same name, but this call will return each name only once. Files that have been hidden will not be returned; to see all versions of a file, including hide markers, use [b2_list_file_versions](https://www.backblaze.com/apidocs/b2-list-file-versions) instead.

\n

To go through all of the file names in a bucket, use a loop like this:

\n

\nstartFileName = null   \nwhile true:\n    response = b2_list_file_names(bucketId = ..., startFileName = startFileName)\n    for file in response.files:\n        process_one_file_name(file)\n    if response.startFileName == null:\n        break\n    startFileName = response.nextFileName\n

\n

### Prefixes and Delimiters

\n

You can optionally specify a file name prefix, which will restrict the results to only files starting with that prefix.

\n

Another option is to specify a delimiter (usually "/") for folder names. If found after the file name prefix, the delimiter is treated as the end of a folder name, and the folder name is returned, replacing all of the files in that folder. Each item returned is either an "upload" (a file) or a "folder" (representing one or many files).

\n

As an example, if you have these files in your bucket:

\n

\n\
\nphotos/alice.jpg \nphotos/alfred.jpg \nphotos/cats/fluffy.jpg \nphotos/cats/mittens.jpg \nphotos/dogs/spot.jpg \nphotos/lilly.jpg\n

\n

With the default prefix of "" and no delimiter, you get all of the files:

\n

\n\
\nupload    photos/alice.jpg \nupload    photos/alfred.jpg \nupload    photos/cats/fluffy.jpg \nupload    photos/cats/mittens.jpg \nupload    photos/dogs/spot.jpg \nupload    photos/lilly.jpg\n

\n

If you use a prefix of "photos/c" you will get the same list as if you specify "photos/cats/" as the prefix:

\n

\n\
\nupload    photos/cats/fluffy.jpg\nupload    photos/cats/mittens.jpg\n

\n

With a prefix of "" (meaning all files), and a delimiter of "/", you would get:

\n

\n\
\nfolder photos/\n

\n

With a prefix of "photos/", and a delimiter of "/", you would get:

\n

\n\
\nupload    photos/alice.jpg\nupload    photos/alfred.jpg\nfolder    photos/cats/\nfolder    photos/dogs/\nupload    photos/lilly.jpg\n

\n

Prefixes are parsed as literal strings, so regular expressions and wildcards cannot be used in this context. For example, a prefix of `.*cats` would only find a match if a file's full name starts with the literal string `.*cats`.

\n

### Bucket and Prefix Restrictions

\n

When using an application key that is restricted to one bucket, and to files matching a name prefix in that bucket, you must only ask about those files. Listing files in other buckets is not allowed. Listing files that do not match the prefix is not allowed, so you must specify a prefix that is at least as restrictive as the one in the application key.

\n

------------------------------------------------------------------------

\n

### API Versions

\n

#### v2: Object Lock (May 11, 2021)

\n

Now returns `fileRetention` and `legalHold`.

\n

#### v2: Server-Side Encryption (March 5, 2021)

\n

Now returns `serverSideEncryption`.

\n

#### v2: Remove application key workaround (Sept 13, 2018)

\n

Listing file names will always return all of the file names you ask for. If your application key has a file name prefix restriction, and you ask for files outside that prefix, the call is unauthorized.

\n

Now returns `accountId` and `bucketId`. Does not return `size` any more; use `contentLength` instead.

\n

#### v1: Workaround for existing applications and application keys (August 9, 2018)

\n

When using an application key with a file name prefix restriction, a request to list files will be filtered to show only files allowed by the application key.

\n

#### v1: Original release (September 22, 2015)

\n

Original release.

\n\
\n

For information on all API versions, view our [API changelog.](https://www.backblaze.com/docs/cloud-storage-native-api-versions)

\n

</div>

\n

An account authorization token, obtained from [b2_authorize_account](https://www.backblaze.com/apidocs/b2-authorize-account). The token must have the `listFiles` capability.

\n

The Object Lock retention settings for this file, if any. This field is filtered based on application key capabilities; the `readFileRetentions` capability is required to access the value. See [Object Lock](https://www.backblaze.com/docs/cloud-storage-enable-object-lock-with-the-native-api) for more details on response structure.

\

This field is omitted when the action is "hide" or "folder".

\n

The Replication Status for this file, if any. This will show either `PENDING`, `COMPLETED`, `FAILED`, or `REPLICA` For details see [Cloud Replication](https://backblaze-prod.us.document360.io/docs/cloud-storage-create-a-cloud-replication-rule-with-the-native-api#check-replication-status)

\

This field is omitted when the file is not part of a replication rule.

\n

When the file is encrypted with [Server-Side Encryption](https://backblaze-prod.us.document360.io/docs/cloud-storage-server-side-encryption#enabling-and-disabling-serverside-encryption), the mode ("SSE-B2" or "SSE-C") and algorithm used to encrypt the data. If the file is not encrypted with Server-Side Encryption, then both mode and algorithm will be `null`.

\

This field is omitted when the action is "hide" or "folder".

\n

What to pass in to `startFileName` for the next search to continue where this one left off, or null if there are no more files. Note this this may not be the name of an actual file, but using it is guaranteed to find the next file in the bucket.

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

\n The request had the wrong fields or illegal values. The message returned with the error will describe the problem.\n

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

| status | code | description |
|----|----|----|
| 429 | too_many_requests | B2 may limit API requests on a per-account basis. For more information on rate limits, please refer to our [guide](https://www.backblaze.com/docs/rate-limits). |

\n

| status | code                | description                                  |
|--------|---------------------|----------------------------------------------|
| 503    | service_unavailable | Timed out while iterating and skipping files |

\n