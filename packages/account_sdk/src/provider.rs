use async_trait::async_trait;
use auto_impl::auto_impl;

// Custom logging macros with "[Account]" prefix using println
macro_rules! debug {
    ($($arg:tt)*) => {
        println!("[Account] DEBUG: {}", format_args!($($arg)*))
    };
}

macro_rules! error {
    ($($arg:tt)*) => {
        println!("[Account] ERROR: {}", format_args!($($arg)*))
    };
}

macro_rules! info {
    ($($arg:tt)*) => {
        println!("[Account] INFO: {}", format_args!($($arg)*))
    };
}

macro_rules! trace {
    ($($arg:tt)*) => {
        println!("[Account] TRACE: {}", format_args!($($arg)*))
    };
}

macro_rules! warn {
    ($($arg:tt)*) => {
        println!("[Account] WARN: {}", format_args!($($arg)*))
    };
}
use starknet::core::types::{
    BlockHashAndNumber, BlockId, BroadcastedDeclareTransaction,
    BroadcastedDeployAccountTransaction, BroadcastedInvokeTransaction, BroadcastedTransaction,
    ConfirmedBlockId, ContractClass, ContractStorageKeys, DeclareTransactionResult,
    DeployAccountTransactionResult, EventFilter, EventsPage, FeeEstimate, Felt, FunctionCall,
    Hash256, InvokeTransactionResult, MaybePendingBlockWithReceipts, MaybePendingBlockWithTxHashes,
    MaybePendingBlockWithTxs, MaybePendingStateUpdate, MessageWithStatus, MsgFromL1,
    SimulatedTransaction, SimulationFlag, SimulationFlagForEstimateFee, StorageProof,
    SyncStatusType, Transaction, TransactionReceiptWithBlockInfo, TransactionStatus,
    TransactionTrace, TransactionTraceWithHash,
};
use starknet::providers::jsonrpc::HttpTransport;
use starknet::providers::{
    JsonRpcClient, Provider, ProviderError, ProviderRequestData, ProviderResponseData,
};
use url::Url;

use crate::account::outside_execution::OutsideExecution;
use crate::execute_from_outside::FeeSource;

#[cfg(test)]
#[path = "provider_test.rs"]
mod provider_test;

#[cfg_attr(not(target_arch = "wasm32"), async_trait)]
#[cfg_attr(target_arch = "wasm32", async_trait(?Send))]
#[auto_impl(&, Arc)]
pub trait CartridgeProvider: Provider + Clone {
    async fn add_execute_outside_transaction(
        &self,
        outside_execution: OutsideExecution,
        address: Felt,
        signature: Vec<Felt>,
        fee_source: Option<FeeSource>,
    ) -> Result<ExecuteFromOutsideResponse, ExecuteFromOutsideError>;
}

#[derive(Debug)]
pub struct CartridgeJsonRpcProvider {
    inner: JsonRpcClient<HttpTransport>,
    rpc_url: Url,
}

impl Clone for CartridgeJsonRpcProvider {
    fn clone(&self) -> Self {
        Self {
            inner: JsonRpcClient::new(HttpTransport::new(self.rpc_url.clone())),
            rpc_url: self.rpc_url.clone(),
        }
    }
}

impl CartridgeJsonRpcProvider {
    pub fn new(rpc_url: Url) -> Self {
        debug!(
            "Creating new CartridgeJsonRpcProvider with URL: {}",
            rpc_url
        );
        Self {
            inner: JsonRpcClient::new(HttpTransport::new(rpc_url.clone())),
            rpc_url,
        }
    }
}

#[cfg_attr(not(target_arch = "wasm32"), async_trait)]
#[cfg_attr(target_arch = "wasm32", async_trait(?Send))]
impl CartridgeProvider for CartridgeJsonRpcProvider {
    async fn add_execute_outside_transaction(
        &self,
        outside_execution: OutsideExecution,
        address: Felt,
        signature: Vec<Felt>,
        fee_source: Option<FeeSource>,
    ) -> Result<ExecuteFromOutsideResponse, ExecuteFromOutsideError> {
        debug!(
            "Adding execute outside transaction for address: {}",
            address
        );
        trace!("Outside execution details: {:?}", outside_execution);
        trace!("Signature length: {}", signature.len());
        if let Some(fee_src) = &fee_source {
            trace!("Fee source: {:?}", fee_src);
        }

        let request = JsonRpcRequest {
            id: 1,
            jsonrpc: "2.0",
            method: "cartridge_addExecuteOutsideTransaction",
            params: OutsideExecutionParams {
                address,
                outside_execution,
                signature,
                fee_source,
            },
        };

        debug!("Sending RPC request to: {}", self.rpc_url);
        trace!("Request method: {}", request.method);

        let client = Client::new();
        let response = match client
            .post(self.rpc_url.as_str())
            .header("Content-Type", "application/json")
            .json(&request)
            .send()
            .await
        {
            Ok(resp) => {
                debug!("Received response with status: {}", resp.status());
                resp
            }
            Err(err) => {
                error!("Failed to send request: {}", err);
                return Err(err.into());
            }
        };

        let json_response: Value = match response.json().await {
            Ok(json) => {
                trace!("Received JSON response: {}", json);
                json
            }
            Err(err) => {
                error!("Failed to parse response as JSON: {}", err);
                return Err(err.into());
            }
        };

        let json_rpc_response: JsonRpcResponse<ExecuteFromOutsideResponse> =
            match serde_json::from_value(json_response) {
                Ok(parsed) => parsed,
                Err(err) => {
                    error!("Failed to deserialize JSON-RPC response: {}", err);
                    return Err(err.into());
                }
            };

        match json_rpc_response {
            JsonRpcResponse::Success { result, .. } => {
                info!(
                    "Successfully added execute outside transaction with hash: {}",
                    result.transaction_hash
                );
                Ok(result)
            }
            JsonRpcResponse::Error { error, .. } => {
                warn!("RPC error: code={}, message={}", error.code, error.message);
                Err(error.into())
            }
        }
    }
}

// Helper macro to log provider method calls
macro_rules! log_provider_call {
    ($method:expr, $($arg:expr),*) => {{
        let method_name = $method;
        debug!("Calling provider method: {}", method_name);
        $(
            trace!("  Argument: {:?}", $arg);
        )*

        let result = $method($($arg),*).await;

        match &result {
            Ok(res) => {
                debug!("Provider method {} completed successfully", method_name);
                trace!("  Result: {:?}", res);
            },
            Err(err) => {
                warn!("Provider method {} failed with error: {}", method_name, err);
            }
        }

        result
    }};
}

#[cfg_attr(not(target_arch = "wasm32"), async_trait)]
#[cfg_attr(target_arch = "wasm32", async_trait(?Send))]
impl Provider for CartridgeJsonRpcProvider {
    async fn get_messages_status(
        &self,
        transaction_hash: Hash256,
    ) -> Result<Vec<MessageWithStatus>, ProviderError> {
        debug!(
            "Getting messages status for transaction hash: {:?}",
            transaction_hash
        );
        let result = self.inner.get_messages_status(transaction_hash).await;
        match &result {
            Ok(messages) => {
                debug!("Successfully retrieved {} messages", messages.len());
                trace!("Messages: {:?}", messages);
            }
            Err(err) => {
                warn!("Failed to get messages status: {}", err);
            }
        }
        result
    }

    async fn get_storage_proof<B, H, A, K>(
        &self,
        block_id: B,
        class_hashes: H,
        contract_addresses: A,
        contracts_storage_keys: K,
    ) -> Result<StorageProof, ProviderError>
    where
        B: AsRef<ConfirmedBlockId> + Send + Sync,
        H: AsRef<[Felt]> + Send + Sync,
        A: AsRef<[Felt]> + Send + Sync,
        K: AsRef<[ContractStorageKeys]> + Send + Sync,
    {
        self.inner
            .get_storage_proof(
                block_id,
                class_hashes,
                contract_addresses,
                contracts_storage_keys,
            )
            .await
    }

    async fn spec_version(&self) -> Result<String, ProviderError> {
        self.inner.spec_version().await
    }

    async fn get_block_with_tx_hashes<B>(
        &self,
        block_id: B,
    ) -> Result<MaybePendingBlockWithTxHashes, ProviderError>
    where
        B: AsRef<BlockId> + Send + Sync,
    {
        self.inner.get_block_with_tx_hashes(block_id).await
    }

    async fn get_block_with_txs<B>(
        &self,
        block_id: B,
    ) -> Result<MaybePendingBlockWithTxs, ProviderError>
    where
        B: AsRef<BlockId> + Send + Sync,
    {
        self.inner.get_block_with_txs(block_id).await
    }

    async fn get_block_with_receipts<B>(
        &self,
        block_id: B,
    ) -> Result<MaybePendingBlockWithReceipts, ProviderError>
    where
        B: AsRef<BlockId> + Send + Sync,
    {
        self.inner.get_block_with_receipts(block_id).await
    }

    async fn get_state_update<B>(
        &self,
        block_id: B,
    ) -> Result<MaybePendingStateUpdate, ProviderError>
    where
        B: AsRef<BlockId> + Send + Sync,
    {
        self.inner.get_state_update(block_id).await
    }

    async fn get_storage_at<A, K, B>(
        &self,
        contract_address: A,
        key: K,
        block_id: B,
    ) -> Result<Felt, ProviderError>
    where
        A: AsRef<Felt> + Send + Sync,
        K: AsRef<Felt> + Send + Sync,
        B: AsRef<BlockId> + Send + Sync,
    {
        self.inner
            .get_storage_at(contract_address, key, block_id)
            .await
    }

    async fn get_transaction_status<H>(
        &self,
        transaction_hash: H,
    ) -> Result<TransactionStatus, ProviderError>
    where
        H: AsRef<Felt> + Send + Sync,
    {
        self.inner.get_transaction_status(transaction_hash).await
    }

    async fn get_transaction_by_hash<H>(
        &self,
        transaction_hash: H,
    ) -> Result<Transaction, ProviderError>
    where
        H: AsRef<Felt> + Send + Sync,
    {
        self.inner.get_transaction_by_hash(transaction_hash).await
    }

    async fn get_transaction_by_block_id_and_index<B>(
        &self,
        block_id: B,
        index: u64,
    ) -> Result<Transaction, ProviderError>
    where
        B: AsRef<BlockId> + Send + Sync,
    {
        self.inner
            .get_transaction_by_block_id_and_index(block_id, index)
            .await
    }

    async fn get_transaction_receipt<H>(
        &self,
        transaction_hash: H,
    ) -> Result<TransactionReceiptWithBlockInfo, ProviderError>
    where
        H: AsRef<Felt> + Send + Sync,
    {
        self.inner.get_transaction_receipt(transaction_hash).await
    }

    async fn get_class<B, H>(
        &self,
        block_id: B,
        class_hash: H,
    ) -> Result<ContractClass, ProviderError>
    where
        B: AsRef<BlockId> + Send + Sync,
        H: AsRef<Felt> + Send + Sync,
    {
        self.inner.get_class(block_id, class_hash).await
    }

    async fn get_class_hash_at<B, A>(
        &self,
        block_id: B,
        contract_address: A,
    ) -> Result<Felt, ProviderError>
    where
        B: AsRef<BlockId> + Send + Sync,
        A: AsRef<Felt> + Send + Sync,
    {
        self.inner
            .get_class_hash_at(block_id, contract_address)
            .await
    }

    async fn get_class_at<B, A>(
        &self,
        block_id: B,
        contract_address: A,
    ) -> Result<ContractClass, ProviderError>
    where
        B: AsRef<BlockId> + Send + Sync,
        A: AsRef<Felt> + Send + Sync,
    {
        self.inner.get_class_at(block_id, contract_address).await
    }

    async fn get_block_transaction_count<B>(&self, block_id: B) -> Result<u64, ProviderError>
    where
        B: AsRef<BlockId> + Send + Sync,
    {
        self.inner.get_block_transaction_count(block_id).await
    }

    async fn call<R, B>(&self, request: R, block_id: B) -> Result<Vec<Felt>, ProviderError>
    where
        R: AsRef<FunctionCall> + Send + Sync,
        B: AsRef<BlockId> + Send + Sync,
    {
        let function_call = request.as_ref();
        debug!(
            "Calling contract function at address: {}",
            function_call.contract_address
        );
        trace!(
            "Entry point selector: {:?}",
            function_call.entry_point_selector
        );
        trace!("Function calldata: {:?}", function_call.calldata);
        trace!("Block ID: {:?}", block_id.as_ref());

        let result = self.inner.call(request, block_id).await;

        match &result {
            Ok(response) => {
                debug!(
                    "Contract call successful, received {} values",
                    response.len()
                );
                trace!("Response values: {:?}", response);
            }
            Err(err) => {
                warn!("Contract call failed: {}", err);
            }
        }

        result
    }

    async fn estimate_fee<R, S, B>(
        &self,
        request: R,
        simulation_flags: S,
        block_id: B,
    ) -> Result<Vec<FeeEstimate>, ProviderError>
    where
        R: AsRef<[BroadcastedTransaction]> + Send + Sync,
        S: AsRef<[SimulationFlagForEstimateFee]> + Send + Sync,
        B: AsRef<BlockId> + Send + Sync,
    {
        self.inner
            .estimate_fee(request, simulation_flags, block_id)
            .await
    }

    async fn estimate_message_fee<M, B>(
        &self,
        message: M,
        block_id: B,
    ) -> Result<FeeEstimate, ProviderError>
    where
        M: AsRef<MsgFromL1> + Send + Sync,
        B: AsRef<BlockId> + Send + Sync,
    {
        self.inner.estimate_message_fee(message, block_id).await
    }

    async fn block_number(&self) -> Result<u64, ProviderError> {
        self.inner.block_number().await
    }

    async fn block_hash_and_number(&self) -> Result<BlockHashAndNumber, ProviderError> {
        self.inner.block_hash_and_number().await
    }

    async fn chain_id(&self) -> Result<Felt, ProviderError> {
        self.inner.chain_id().await
    }

    async fn syncing(&self) -> Result<SyncStatusType, ProviderError> {
        self.inner.syncing().await
    }

    async fn get_events(
        &self,
        filter: EventFilter,
        continuation_token: Option<String>,
        chunk_size: u64,
    ) -> Result<EventsPage, ProviderError> {
        self.inner
            .get_events(filter, continuation_token, chunk_size)
            .await
    }

    async fn get_nonce<B, A>(&self, block_id: B, contract_address: A) -> Result<Felt, ProviderError>
    where
        B: AsRef<BlockId> + Send + Sync,
        A: AsRef<Felt> + Send + Sync,
    {
        self.inner.get_nonce(block_id, contract_address).await
    }

    async fn add_invoke_transaction<I>(
        &self,
        invoke_transaction: I,
    ) -> Result<InvokeTransactionResult, ProviderError>
    where
        I: AsRef<BroadcastedInvokeTransaction> + Send + Sync,
    {
        let tx = invoke_transaction.as_ref();
        info!("Adding invoke transaction to the blockchain");
        debug!("Sender address: {}", tx.sender_address);
        trace!("Transaction details: {:?}", tx);

        let result = self.inner.add_invoke_transaction(invoke_transaction).await;

        match &result {
            Ok(tx_result) => {
                info!(
                    "Successfully added invoke transaction with hash: {}",
                    tx_result.transaction_hash
                );
                debug!("Transaction details: {:?}", tx_result);
            }
            Err(err) => {
                error!("Failed to add invoke transaction: {}", err);
            }
        }

        result
    }

    async fn add_declare_transaction<D>(
        &self,
        declare_transaction: D,
    ) -> Result<DeclareTransactionResult, ProviderError>
    where
        D: AsRef<BroadcastedDeclareTransaction> + Send + Sync,
    {
        let tx = declare_transaction.as_ref();
        info!("Adding declare transaction to the blockchain");
        debug!("Sender address: {}", tx.sender_address);
        trace!("Transaction details: {:?}", tx);

        let result = self
            .inner
            .add_declare_transaction(declare_transaction)
            .await;

        match &result {
            Ok(tx_result) => {
                info!(
                    "Successfully added declare transaction with hash: {}",
                    tx_result.transaction_hash
                );
                debug!("Class hash: {}", tx_result.class_hash);
                trace!("Transaction details: {:?}", tx_result);
            }
            Err(err) => {
                error!("Failed to add declare transaction: {}", err);
            }
        }

        result
    }

    async fn add_deploy_account_transaction<D>(
        &self,
        deploy_account_transaction: D,
    ) -> Result<DeployAccountTransactionResult, ProviderError>
    where
        D: AsRef<BroadcastedDeployAccountTransaction> + Send + Sync,
    {
        let tx = deploy_account_transaction.as_ref();
        info!("Adding deploy account transaction to the blockchain");
        debug!("Contract address salt: {}", tx.contract_address_salt);
        trace!("Transaction details: {:?}", tx);

        let result = self
            .inner
            .add_deploy_account_transaction(deploy_account_transaction)
            .await;

        match &result {
            Ok(tx_result) => {
                info!(
                    "Successfully added deploy account transaction with hash: {}",
                    tx_result.transaction_hash
                );
                debug!("Contract address: {}", tx_result.contract_address);
                trace!("Transaction details: {:?}", tx_result);
            }
            Err(err) => {
                error!("Failed to add deploy account transaction: {}", err);
            }
        }

        result
    }

    async fn trace_transaction<H>(
        &self,
        transaction_hash: H,
    ) -> Result<TransactionTrace, ProviderError>
    where
        H: AsRef<Felt> + Send + Sync,
    {
        debug!(
            "Tracing transaction with hash: {:?}",
            transaction_hash.as_ref()
        );

        let result = self.inner.trace_transaction(transaction_hash).await;

        match &result {
            Ok(trace) => {
                debug!("Successfully retrieved transaction trace");
                trace!("Trace details: {:?}", trace);
            }
            Err(err) => {
                warn!("Failed to trace transaction: {}", err);
            }
        }

        result
    }

    async fn simulate_transactions<B, T, S>(
        &self,
        block_id: B,
        transactions: T,
        simulation_flags: S,
    ) -> Result<Vec<SimulatedTransaction>, ProviderError>
    where
        B: AsRef<BlockId> + Send + Sync,
        T: AsRef<[BroadcastedTransaction]> + Send + Sync,
        S: AsRef<[SimulationFlag]> + Send + Sync,
    {
        let txs = transactions.as_ref();
        debug!(
            "Simulating {} transactions at block: {:?}",
            txs.len(),
            block_id.as_ref()
        );
        trace!("Simulation flags: {:?}", simulation_flags.as_ref());
        trace!("Transactions: {:?}", txs);

        let result = self
            .inner
            .simulate_transactions(block_id, transactions, simulation_flags)
            .await;

        match &result {
            Ok(simulated_txs) => {
                debug!(
                    "Successfully simulated {} transactions",
                    simulated_txs.len()
                );
                for (i, tx) in simulated_txs.iter().enumerate() {
                    trace!("Simulated transaction #{} result: {:?}", i, tx);
                }
            }
            Err(err) => {
                warn!("Failed to simulate transactions: {}", err);
            }
        }

        result
    }

    async fn trace_block_transactions<B>(
        &self,
        block_id: B,
    ) -> Result<Vec<TransactionTraceWithHash>, ProviderError>
    where
        B: AsRef<BlockId> + Send + Sync,
    {
        self.inner.trace_block_transactions(block_id).await
    }

    async fn batch_requests<R>(
        &self,
        requests: R,
    ) -> Result<Vec<ProviderResponseData>, ProviderError>
    where
        R: AsRef<[ProviderRequestData]> + Send + Sync,
    {
        let reqs = requests.as_ref();
        info!("Sending batch request with {} requests", reqs.len());

        for (i, req) in reqs.iter().enumerate() {
            debug!("Batch request #{}: {:?}", i, req);
        }

        let result = self.inner.batch_requests(requests).await;

        match &result {
            Ok(responses) => {
                info!(
                    "Batch request successful, received {} responses",
                    responses.len()
                );
                for (i, resp) in responses.iter().enumerate() {
                    debug!("Batch response #{}: {:?}", i, resp);
                }
            }
            Err(err) => {
                error!("Batch request failed: {}", err);
            }
        }

        result
    }
}

use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use serde_with::serde_as;
use starknet::{
    core::{serde::unsigned_field_element::UfeHex, types::StarknetError},
    providers::jsonrpc::{JsonRpcClientError, JsonRpcError, JsonRpcResponse},
};

#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct JsonRpcRequest<T> {
    id: u64,
    jsonrpc: &'static str,
    method: &'static str,
    params: T,
}

#[serde_as]
#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub struct OutsideExecutionParams {
    #[serde_as(as = "UfeHex")]
    pub address: Felt,
    pub outside_execution: OutsideExecution,
    #[serde_as(as = "Vec<UfeHex>")]
    pub signature: Vec<Felt>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fee_source: Option<FeeSource>,
}

#[serde_as]
#[derive(Debug, Deserialize, Serialize)]
pub struct ExecuteFromOutsideResponse {
    #[serde_as(as = "UfeHex")]
    pub transaction_hash: Felt,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct PaymasterRPCError {
    pub code: u32,
    pub message: String,
}

impl std::fmt::Display for PaymasterRPCError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Code: {}, Message: {}", self.code, self.message)
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ExecuteFromOutsideError {
    #[error("Serialization error: {0}")]
    Serialization(#[from] serde_json::Error),
    #[error(transparent)]
    ProviderError(#[from] ProviderError),
    #[error("Execution time not yet reached")]
    ExecutionTimeNotReached,
    #[error("Execution time has passed")]
    ExecutionTimePassed,
    #[error("Invalid caller for this transaction")]
    InvalidCaller,
    #[error("Rate limit exceeded")]
    RateLimitExceeded,
    #[error("Paymaster not supported")]
    ExecuteFromOutsideNotSupported(String),
}

impl From<JsonRpcError> for ExecuteFromOutsideError {
    fn from(error: JsonRpcError) -> Self {
        match error {
            err if err.message.contains("execution time not yet reached") => {
                ExecuteFromOutsideError::ExecutionTimeNotReached
            }
            err if err.message.contains("execution time has passed") => {
                ExecuteFromOutsideError::ExecutionTimePassed
            }
            err if err.message.contains("invalid caller") => ExecuteFromOutsideError::InvalidCaller,
            err if err.code == -32005 => ExecuteFromOutsideError::RateLimitExceeded,
            err if err.code == -32003 || err.code == -32004 => {
                ExecuteFromOutsideError::ExecuteFromOutsideNotSupported(err.message)
            }
            _ => match TryInto::<StarknetError>::try_into(&error) {
                Ok(starknet_error) => ExecuteFromOutsideError::ProviderError(
                    ProviderError::StarknetError(starknet_error),
                ),
                Err(_) => ExecuteFromOutsideError::ProviderError(ProviderError::StarknetError(
                    StarknetError::UnexpectedError(error.message),
                )),
            },
        }
    }
}

impl From<reqwest::Error> for ExecuteFromOutsideError {
    fn from(error: reqwest::Error) -> Self {
        ExecuteFromOutsideError::ProviderError(
            JsonRpcClientError::<reqwest::Error>::TransportError(error).into(),
        )
    }
}
