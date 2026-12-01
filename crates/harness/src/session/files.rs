use super::B2Session;

use crate::types::errors::{B2ApiError, HarnessError};
use crate::types::files::*;
use crate::utils::constants::{BACK_BLAZE_API, BACK_BLAZE_API_VERSION};
use reqwest::header::AUTHORIZATION;
use serde::Deserialize;
use sha1::{Digest, Sha1};
use std::error::Error;
use std::{
    fs::{File, read},
    io::{self, Read},
    path::Path,
};

impl B2Session {
    pub async fn b2_upload_file(
        &self,
        upload_auth_token: String,
        upload_url: String,
        file_path: &Path,
    ) -> Result<UploadFileResponse, HarnessError> {
        let file_bytes = tokio::fs::read(file_path)
            .await
            .map_err(|e| HarnessError::Io {
                path: file_path.display().to_string(),
                source: e,
            })?;
        let file_size = file_bytes.len();
        let file_name = std::path::Path::new(file_path)
            .file_name()
            .ok_or_else(|| HarnessError::Io {
                path: file_path.display().to_string(),
                source: io::Error::new(io::ErrorKind::InvalidInput, "path has no filename"),
            })?
            .to_string_lossy()
            .to_string();
        let sha1_content = hex::encode(Sha1::digest(&file_bytes));
        let res = self
            .client
            .post(upload_url)
            .header(AUTHORIZATION, upload_auth_token)
            .header("X-Bz-File-Name", file_name)
            .header("X-Bz-Content-Sha1", sha1_content)
            .header("Content-Type", "b2/x-auto")
            .header("Content-Length", file_size)
            .body(file_bytes)
            .send()
            .await?;
        let res = self.b2_or_err(res).await?;
        let response_json: UploadFileResponse = res.json().await?;

        Ok(response_json)
    }
    pub async fn b2_get_file_info(
        &self,
        file_id: &String,
    ) -> Result<GetFileInfoResponse, Box<dyn Error>> {
        {
            let res = self
                .client
                .post(format!(
                    "{}/b2api/{}/b2_get_file_info",
                    self.auth.api_info.storage_api.api_url, BACK_BLAZE_API_VERSION
                ))
                .header(AUTHORIZATION, self.auth.authorization_token.clone())
                .json(&serde_json::json!({
                    "fileId": file_id
                }))
                .send()
                .await?;
            let res = self.b2_or_err(res).await?;
            let response_json: GetFileInfoResponse = res.json().await?;

            Ok(response_json)
        }
    }

    pub async fn b2_get_upload_url(
        &self,
        bucket_id: String,
    ) -> Result<GetUploadUrlResponse, Box<dyn Error>> {
        let res = self
            .client
            .post(format!(
                "{}/b2api/{}/b2_get_upload_url",
                self.auth.api_info.storage_api.api_url, BACK_BLAZE_API_VERSION
            ))
            .header(AUTHORIZATION, self.auth.authorization_token.clone())
            .json(&serde_json::json!({
                "bucketId": bucket_id
            }))
            .send()
            .await?;
        let res = self.b2_or_err(res).await?;
        let response_json: GetUploadUrlResponse = res.json().await?;

        Ok(response_json)
    }

    pub async fn b2_get_upload_part_url(
        &self,
        file_id: String,
    ) -> Result<GetUploadPartUrlResponse, Box<dyn Error>> {
        let res = self
            .client
            .get(format!(
                "{}/b2api/{}/b2_get_upload_part_url",
                self.auth.api_info.storage_api.api_url, BACK_BLAZE_API_VERSION
            ))
            .header(AUTHORIZATION, self.auth.authorization_token.clone())
            .json(&serde_json::json!({
                "fileId": file_id
            }))
            .send()
            .await?;
        let res = self.b2_or_err(res).await?;
        let response_json: GetUploadPartUrlResponse = res.json().await?;

        Ok(response_json)
    }

    pub async fn b2_copy_part(
        &self,
        source_file_id: String,
        large_file_id: String,
        part_number: u32,
        //NOTE: This is for when you want to partially copy the file
        //file_size_range: u32
    ) -> Result<CopyPartResponse, Box<dyn Error>> {
        let res = self
            .client
            .post(format!(
                "{}/b2api/{}/b2_copy_part",
                self.auth.api_info.storage_api.api_url, BACK_BLAZE_API_VERSION
            ))
            .header(AUTHORIZATION, self.auth.authorization_token.clone())
            .json(&serde_json::json!({
                "sourceFileId": source_file_id,
                "largeFileId": large_file_id,
                "partNumber": part_number,
                //NOTE: This is for when you want to partially copy the file
                //"range": format!("bytes=1000-2000")
            }))
            .send()
            .await?;
        let res = self.b2_or_err(res).await?;
        let response_json: CopyPartResponse = res.json().await?;

        Ok(response_json)
    }

    pub async fn b2_copy_file(
        &self,
        source_file_id: String,
        file_name: String,
        //NOTE: This is for when you want to partially copy the file
        //file_size_range: u32
    ) -> Result<CopyFileResponse, Box<dyn Error>> {
        let res = self
            .client
            .post(format!(
                "{}/b2api/{}/b2_copy_file",
                self.auth.api_info.storage_api.api_url, BACK_BLAZE_API_VERSION
            ))
            .json(&serde_json::json!({
                "sourceFileId": source_file_id,
                "fileName": file_name,
                //NOTE: This is for when you want to partially copy the file
                //"range": format!("bytes=1000-2000")
            }))
            .header(AUTHORIZATION, self.auth.authorization_token.clone())
            .send()
            .await?;
        let res = self.b2_or_err(res).await?;
        let response_json: CopyFileResponse = res.json().await?;

        Ok(response_json)
    }

    pub async fn b2_cancel_large_file(
        &self,
        file_id: String,
    ) -> Result<CancelLargeFileResponse, Box<dyn Error>> {
        let url = format!(
            "{}/b2api/{}/b2_cancel_large_file",
            self.auth.api_info.storage_api.api_url, BACK_BLAZE_API_VERSION
        );
        let res = self
            .client
            .post(url)
            .json(&serde_json::json!({
                "fileId": file_id
            }))
            .header(AUTHORIZATION, self.auth.authorization_token.clone())
            .send()
            .await?;
        let res = self.b2_or_err(res).await?;
        let response_json: CancelLargeFileResponse = res.json().await?;

        Ok(response_json)
    }

    pub async fn b2_upload_part(
        &self,
        upload_auth_token: String,
        upload_part_url: String,
        file_path: &Path,
        min_part_size: Option<u32>,
    ) -> Result<Vec<String>, Box<dyn Error>> {
        //NOTE: Ideal for small files but not ideal for large files, see T008
        let file_bytes = tokio::fs::read(file_path).await?; // one read, whole file                                                                                                                   
        let part_size = 5 * 1024 * 1024 * 1024;

        let mut part_sha1s: Vec<String> = Vec::new();
        let mut part_no = 1u32;

        for chunk in file_bytes.chunks(part_size) {
            let sha = hex::encode(Sha1::digest(chunk));
            let response = self
                .client
                .post(&upload_part_url)
                .header("Authorization", &upload_auth_token)
                .header("X-Bz-Part-Number", part_no)
                .header("X-Bz-Content-Sha1", &sha)
                .body(chunk.to_vec())
                .send()
                .await?;
            let _response = self.b2_or_err(response).await?;
            part_sha1s.push(sha);
            part_no += 1;
        }
        // part_sha1s is now what b2_finish_large_file wants

        Ok(part_sha1s)
    }

    pub async fn b2_delete_file_version(
        &self,
        file_name: String,
        file_id: String,
    ) -> Result<DeleteFileVersionResponse, Box<dyn Error>> {
        let res = self
            .client
            .post(format!(
                "{}/b2api/{}/b2_delete_file_version",
                self.auth.api_info.storage_api.api_url, BACK_BLAZE_API_VERSION
            ))
            .header(AUTHORIZATION, self.auth.authorization_token.clone())
            .json(&serde_json::json!({
                "fileName": file_name,
                "fileId": file_id
            }))
            .send()
            .await?;
        let res = self.b2_or_err(res).await?;
        let response_json: DeleteFileVersionResponse = res.json().await?;

        Ok(response_json)
    }

    pub async fn b2_download_file_by_id(
        &self,
        file_id: &String,
    ) -> Result<DownloadedFile, Box<dyn Error>> {
        let res = self
            .client
            .get(format!(
                "{}/b2api/{}/b2_download_file_by_id?fileId={}",
                self.auth.api_info.storage_api.download_url, BACK_BLAZE_API_VERSION, file_id
            ))
            .header(AUTHORIZATION, self.auth.authorization_token.clone())
            .send()
            .await?;
        let res = self.b2_or_err(res).await?;
        let headers = res.headers().clone();
        let bytes = res.bytes().await?;
        let mut file = DownloadedFile::from_headers(&headers)?;
        file.bytes = bytes.to_vec();
        Ok(file)
    }

    pub async fn b2_finish_large_file(
        &self,
        file_parts_hashes: Vec<String>,
        file_id: String,
    ) -> Result<FinishLargeFileUploadResponse, Box<dyn Error>> {
        let res = self
            .client
            .post(format!(
                "{}/b2api/{}/b2_finish_large_file",
                self.auth.api_info.storage_api.api_url, BACK_BLAZE_API_VERSION
            ))
            .json(&serde_json::json!({
                "fileId": file_id,
                "partSha1Array": file_parts_hashes
            }))
            .header(AUTHORIZATION, self.auth.authorization_token.clone())
            .send()
            .await?;
        let res = self.b2_or_err(res).await?;
        let response_json: FinishLargeFileUploadResponse = res.json().await?;

        Ok(response_json)
    }

    pub async fn b2_get_download_authorization(
        &self,
        valid_duration: u32,
        bucket_id: String,
        file_name_prefix: String,
    ) -> Result<GetDownloadAuthorizationResponse, Box<dyn Error>> {
        let res = self
            .client
            .post(format!(
                "{}/b2api/{}/b2_get_download_authorization",
                self.auth.api_info.storage_api.api_url, BACK_BLAZE_API_VERSION
            ))
            .json(&serde_json::json!({
                "bucketId": bucket_id,
                "fileNamePrefix": file_name_prefix,
                "validDurationInSeconds": valid_duration
            }))
            .header(AUTHORIZATION, self.auth.authorization_token.clone())
            .send()
            .await?;
        let res = self.b2_or_err(res).await?;
        let response_json: GetDownloadAuthorizationResponse = res.json().await?;

        Ok(response_json)
    }

    pub async fn b2_hide_file(
        &self,
        file_name: String,
        bucket_id: String,
    ) -> Result<HideFileResponse, Box<dyn Error>> {
        let res = self
            .client
            .post(format!(
                "{}/b2api/{}/b2_hide_file",
                self.auth.api_info.storage_api.api_url, BACK_BLAZE_API_VERSION
            ))
            .json(&serde_json::json!({
                "bucketId": bucket_id,
                "fileName": file_name,
            }))
            .header(AUTHORIZATION, self.auth.authorization_token.clone())
            .send()
            .await?;
        let res = self.b2_or_err(res).await?;
        let response_json: HideFileResponse = res.json().await?;

        Ok(response_json)
    }

    pub async fn b2_list_file_names(
        &self,
        bucket_id: String,
    ) -> Result<ListFileNamesResponse, Box<dyn Error>> {
        let res = self
            .client
            .get(format!(
                "{}/b2api/{}/b2_list_file_names",
                self.auth.api_info.storage_api.api_url, BACK_BLAZE_API_VERSION
            ))
            .json(&serde_json::json!({
                "bucketId": bucket_id,
            }))
            .header(AUTHORIZATION, self.auth.authorization_token.clone())
            .send()
            .await?;
        let res = self.b2_or_err(res).await?;
        let response_json: ListFileNamesResponse = res.json().await?;

        Ok(response_json)
    }

    pub async fn b2_list_file_versions(
        &self,
        bucket_id: String,
    ) -> Result<ListFileVersionsResponse, Box<dyn Error>> {
        let res = self
            .client
            .get(format!(
                "{}/b2api/{}/b2_list_file_versions",
                self.auth.api_info.storage_api.api_url, BACK_BLAZE_API_VERSION
            ))
            .json(&serde_json::json!({
                "bucketId": bucket_id,
            }))
            .header(AUTHORIZATION, self.auth.authorization_token.clone())
            .send()
            .await?;
        let res = self.b2_or_err(res).await?;
        let response_json: ListFileVersionsResponse = res.json().await?;

        Ok(response_json)
    }

    pub async fn b2_list_parts(
        &self,
        file_id: String,
    ) -> Result<ListFilePartsResponse, Box<dyn Error>> {
        let res = self
            .client
            .get(format!(
                "{}/b2api/{}/b2_list_parts",
                self.auth.api_info.storage_api.api_url, BACK_BLAZE_API_VERSION
            ))
            .json(&serde_json::json!({
                "fileId": file_id,
            }))
            .header(AUTHORIZATION, self.auth.authorization_token.clone())
            .send()
            .await?;
        let res = self.b2_or_err(res).await?;
        let response_json: ListFilePartsResponse = res.json().await?;

        Ok(response_json)
    }

    pub async fn b2_list_unfinished_large_files(
        &self,
        bucket_id: String,
    ) -> Result<ListFilePartsResponse, Box<dyn Error>> {
        let res = self
            .client
            .get(format!(
                "{}/b2api/{}/b2_list_unfinished_large_files",
                self.auth.api_info.storage_api.api_url, BACK_BLAZE_API_VERSION
            ))
            .json(&serde_json::json!({
                "bucketId": bucket_id,
            }))
            .header(AUTHORIZATION, self.auth.authorization_token.clone())
            .send()
            .await?;
        let res = self.b2_or_err(res).await?;
        let response_json: ListFilePartsResponse = res.json().await?;

        Ok(response_json)
    }

    pub async fn b2_start_large_file(
        &self,
        bucket_id: String,
        file_name: String,
        content_type: String,
    ) -> Result<StartLargeFileResponse, Box<dyn Error>> {
        let res = self
            .client
            .post(format!(
                "{}/b2api/{}/b2_start_large_file",
                self.auth.api_info.storage_api.api_url, BACK_BLAZE_API_VERSION
            ))
            .json(&serde_json::json!({
                "bucketId": bucket_id,
                "fileName": file_name,
                "contentType": content_type,
            }))
            .header(AUTHORIZATION, self.auth.authorization_token.clone())
            .send()
            .await?;
        let res = self.b2_or_err(res).await?;
        let response_json: StartLargeFileResponse = res.json().await?;

        Ok(response_json)
    }

    pub async fn b2_update_file_legal_hold(
        &self,
        file_id: String,
        file_name: String,
        legal_hold: String,
    ) -> Result<UpdateLegalHoldResponse, Box<dyn Error>> {
        let res = self
            .client
            .post(format!(
                "{}/b2api/{}/b2_update_file_legal_hold",
                self.auth.api_info.storage_api.api_url, BACK_BLAZE_API_VERSION
            ))
            .json(&serde_json::json!({
                "fileName": file_name,
                "fileId": file_id,
                "legalHold": legal_hold,
            }))
            .header(AUTHORIZATION, self.auth.authorization_token.clone())
            .send()
            .await?;
        let res = self.b2_or_err(res).await?;
        let response_json: UpdateLegalHoldResponse = res.json().await?;

        Ok(response_json)
    }

    pub async fn b2_update_file_retention(
        &self,
        file_id: String,
        file_name: String,
        retain_until_timestamp: u64,
        mode: String,
    ) -> Result<UpdateFileRetentionResponse, Box<dyn Error>> {
        let file_retention_value = UpdateFileRetentionResponse {
            file_name: file_name,
            file_id: file_id,
            file_retention: FileRetentionValue {
                mode: Some(mode),
                retain_until_timestamp: Some(retain_until_timestamp),
            },
        };
        let res = self
            .client
            .post(format!(
                "{}/b2api/{}/b2_update_file_retention",
                self.auth.api_info.storage_api.api_url, BACK_BLAZE_API_VERSION
            ))
            .json(&serde_json::to_string_pretty(&file_retention_value).unwrap())
            .header(AUTHORIZATION, self.auth.authorization_token.clone())
            .send()
            .await?;
        let res = self.b2_or_err(res).await?;
        let response_json: UpdateFileRetentionResponse = res.json().await?;

        Ok(response_json)
    }
}
