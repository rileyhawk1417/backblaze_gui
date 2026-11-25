---
source: https://www.backblaze.com/apidocs/b2-authorize-account
fetched: 2026-11-24
api: "B2 Native API (v4)"
---

<div id="doc_main_content" class="main_content_block">

Contents x

- [<span class="article-title"> Welcome to Backblaze B2 API Documentation </span>](introduction-to-api-documentation)
- [<span class="article-title"> S3 Compatible API </span>](introduction-to-the-s3-compatible-api)
- [<span class="article-title"> Partner API </span>](introduction-to-the-partner-api)
- [<span class="article-title"> B2 Native API </span>](introduction-to-the-b2-native-api)
- [<span class="article-title"> Public Organizations API </span>](introduction-to-the-public-organizations-api)
- [<span class="article-title"> Backblaze IAM and STS API </span>](introduction-to-the-iam-sts-api)

------------------------------------------------------------------------

b2_authorize_account

- 11 Sep 2026

<!-- -->

-  Print
-  Dark Light

Contents

# b2_authorize_account

- Updated on 11 Sep 2026

<!-- -->

-  Print
-  Dark Light

------------------------------------------------------------------------

Article summary<span id="close-ai-article-summary" class="close"></span>

Did you find this summary helpful?

Thank you for your feedbackGet/b2api/v4/b2_authorize_account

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

Header parametersAuthorizationstring<span class="api-required">Required</span>

An <a href="https://en.wikipedia.org/wiki/Basic_access_authentication" target="_blank">HTTP basic auth</a> value constructed as follows:

- The application key id and application key are combined into a string in the format "applicationKeyId:applicationKey".
- The combined string is <a href="https://en.wikipedia.org/wiki/Base64" target="_blank">Base64</a> encoded.
- "Basic" is put before the encoded string.

Responses200

The request succeeded.

application/jsonAuthorization token returnedAuthorization token returned

``` json
{
  "accountId": "ACCOUNT_ID",
  "apiInfo": {
    "storageApi": {
      "absoluteMinimumPartSize": 5000000,
      "apiUrl": "https://api001.backblazeb2.com",
      "allowed": {
        "buckets": [
          {
            "id": "bucketId1",
            "name": "bucketIdName1"
          },
          {
            "id": "bucketId2",
            "name": "bucketIdName2"
          },
          {
            "id": "bucketId3",
            "name": null
          }
        ],
        "capabilities": [
          "listAllBucketNames",
          "listBuckets",
          "writeBuckets",
          "readBuckets",
          "listFiles",
          "readFiles",
          "shareFiles",
          "writeFiles",
          "deleteFiles",
          "readBucketEncryption",
          "writeBucketEncryption",
          "readBucketNotifications",
          "writeBucketNotifications",
          "bypassGovernance",
          "readBucketRetentions",
          "writeBucketRetentions",
          "readFileRetentions",
          "writeFileRetentions",
          "readFileLegalHolds",
          "writeFileLegalHolds"
        ],
        "namePrefix": null
      },
      "downloadUrl": "https://f001.backblazeb2.com",
      "recommendedPartSize": 100000000,
      "s3ApiUrl": "https://s3.us-west-001.backblazeb2.com"
    },
    "groupsApi": {
      "capabilities": [
        "all"
      ],
      "groupsApiUrl": "https://apiNNN.backblazeb2.com",
      "infoType": "groupsApi"
    }
  },
  "applicationKeyExpirationTimestamp": null,
  "authorizationToken": "AUTHORIZATION_TOKEN"
}
```

Expand All<span class="data-type-name nested-object-ml">object </span>accountId<span class="data-type-name">string </span>

The identifier for the account.

ExampleACCOUNT_IDapiInfo<span class="data-type-name nested-object-ml">object </span>

A data structure that groups the information you need by API suite.

groupsApi<span class="data-type-name nested-object-ml">object </span>

A data structure that contains the information you need for the Partner API.

capabilities<span class="data-type-name">Array of string </span>

A list of strings, each one naming a capability the new key should have.

Example\[ "all" \]<span class="data-type-name">string </span>groupsApiUrl<span class="data-type-name">string </span>

The base URL for all Partner API calls.

Examplehttps://apiNNN.backblazeb2.cominfoType<span class="data-type-name">string </span>

The API type that the information in the object corresponds to.

ExamplegroupsApistorageApi<span class="data-type-name nested-object-ml">object </span>

A data structure that contains the information you need for the B2 Native API.

absoluteMinimumPartSize<span class="data-type-name">integer </span>

The smallest possible size of a part of a large file (except the last one). This is smaller than the `recommendedPartSize`. If you use it, you may find that it takes longer overall to upload a large file.

Example5000000apiUrl<span class="data-type-name">string </span>

The base URL to use for all API calls except for uploading and downloading files.

Examplehttps://apiNNN.backblazeb2.comallowed<span class="data-type-name nested-object-ml">object </span>buckets<span class="data-type-name">Array </span>Example\[ { "id": "bucketId1", "name": "bucketIdName1" }, { "id": "bucketId2", "name": "bucketIdName2" }, { "id": "bucketId3", "name": null } \]capabilities<span class="data-type-name">Array of string </span>

A list of strings, each one naming a capability the key has.

Example\[ "deleteFiles", "deleteKeys", "readBucketEncryption", "writeKeys", "writeBuckets", "writeBucketReplications", "readBucketReplications", "readBucketNotifications", "deleteBuckets", "readBuckets", "bypassGovernance", "readFileLegalHolds", "readFiles", "listAllBucketNames", "readBucketRetentions", "writeBucketNotifications", "writeBucketRetentions", "writeFileLegalHolds", "shareFiles", "writeFiles", "listKeys", "listBuckets", "listFiles", "writeFileRetentions", "writeBucketEncryption", "readFileRetentions" \]<span class="data-type-name">string </span>Valid values\[ "deleteFiles", "deleteKeys", "readBucketEncryption", "writeKeys", "writeBuckets", "writeBucketNotifications", "writeBucketReplications", "readBucketNotifications", "readBucketReplications", "deleteBuckets", "readBuckets", "bypassGovernance", "readFileLegalHolds", "readFiles", "listAllBucketNames", "readBucketRetentions", "writeBucketRetentions", "writeFileLegalHolds", "shareFiles", "writeFiles", "listKeys", "listBuckets", "listFiles", "writeFileRetentions", "writeBucketEncryption", "readFileRetentions" \]namePrefix<span class="data-type-name">string </span>

When present, access is restricted to files whose names start with the prefix

ExamplemyFilePrefixdownloadUrl<span class="data-type-name">string </span>

The base URL to use for downloading files.

Examplehttps://f001.backblazeb2.comrecommendedPartSize<span class="data-type-name">integer </span>

The recommended file part size.

Example100000000s3ApiUrl<span class="data-type-name">string </span>

The base URL to use for all API calls using the [S3 compatible API](https://www.backblaze.com/apidocs/introduction-to-the-s3-compatible-api).

Examplehttps://s3.us-west-NNN.backblazeb2.comauthorizationToken<span class="data-type-name">string </span>

An authorization token to use with all calls, other than b2_authorize_account, that need an Authorization header. This authorization token is valid for at most 24 hours.

ExampleAUTHORIZATION_TOKENapplicationKeyExpirationTimestamp<span class="data-type-name">integer </span>

Expiration timestamp for the application key.

Examplenull400

| status | code | description |
|----|----|----|
| 400 | bad_bucket_id | The requested bucket ID does not match an existing bucket. |
| 400 | bad_request | The request had the wrong fields or illegal values. The message returned with the error will describe the problem. |

application/json<span class="data-type-name nested-object-ml">object </span>status<span class="data-type-name">integer </span>

The numeric HTTP status code. Always matches the status in the HTTP response.

Example400code<span class="data-type-name">string </span>

A single-identifier code that identifies the error.

Exampleinvalid_bucket_namemessage<span class="data-type-name">string </span>

A human-readable message, in English, saying what went wrong.

Examplebucket name is too long401

| status | code | description |
|----|----|----|
| 401 | unauthorized | The `applicationKeyId` and/or the `applicationKey` are wrong. |
| 401 | unsupported | The `applicationKeyId` is valid, but cannot be used with this version of the B2 Native API. The message contains information about the problem. |

403

| status | code | description |
|----|----|----|
| 403 | transaction_cap_exceeded | Transaction cap exceeded. Daily transaction caps apply to non-paying accounts. To view or adjust your caps, [sign in](https://secure.backblaze.com/user_signin.htm) to your B2 Cloud Storage account online and select the Caps & Alerts link in the B2 Cloud Storage section of the sidebar. |

------------------------------------------------------------------------

Was this article helpful?

Yes

No

Thank you for your feedback! Our team will get back to youHow can we improve this article?Your feedback

Need more information

Difficult to understand

Inaccurate or irrelevant content

Missing/broken link

OthersCommentComment (Optional)

Character limit : 500Please enter your commentEmail (Optional)Email

Notify me about change\
Please enter a valid email

Cancel

------------------------------------------------------------------------

###### What's Next

- [b2_cancel_large_file](/apidocs/b2-cancel-large-file)

</div>