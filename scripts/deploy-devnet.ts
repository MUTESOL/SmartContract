import * as anchor from "@coral-xyz/anchor";
import { Program } from "@coral-xyz/anchor";
import { ScSolana } from "../target/types/sc_solana";
import {
  PublicKey,
  Keypair,
  SystemProgram,
  LAMPORTS_PER_SOL,
} from "@solana/web3.js";
import {
  TOKEN_PROGRAM_ID,
  createMint,
  getOrCreateAssociatedTokenAccount,
} from "@solana/spl-token";

/**
 * Deployment script for StackSave on Solana Devnet
 *
 * This script will:
 * 1. Initialize the protocol
 * 2. Create savings token mints (sUSDC, sIDRX)
 * 3. Add currency configurations
 * 4. Initialize token faucets for testing
 * 5. Output all important addresses
 */

async function main() {
  // Setup
  const provider = anchor.AnchorProvider.env();
  anchor.setProvider(provider);

  const program = anchor.workspace.ScSolana as Program<ScSolana>;
  const connection = provider.connection;
  const wallet = provider.wallet as anchor.Wallet;

  console.log("🚀 Starting StackSave Solana Deployment on Devnet");
  console.log("=".repeat(60));
  console.log(`Wallet: ${wallet.publicKey.toString()}`);
  console.log(`Program ID: ${program.programId.toString()}`);
  console.log(`Cluster: ${connection.rpcEndpoint}`);
  console.log("=".repeat(60));

  // Check wallet balance
  const balance = await connection.getBalance(wallet.publicKey);
  console.log(`\nWallet Balance: ${balance / LAMPORTS_PER_SOL} SOL`);

  if (balance < 5 * LAMPORTS_PER_SOL) {
    console.warn("⚠️  Low balance! You may need more SOL for deployment.");
    console.log("Run: solana airdrop 2");
  }

  // Generate accounts
  const treasury = Keypair.generate();
  const rewardPool = Keypair.generate();

  console.log(`\n📋 Generated Addresses:`);
  console.log(`Treasury: ${treasury.publicKey.toString()}`);
  console.log(`Reward Pool: ${rewardPool.publicKey.toString()}`);

  // Derive PDAs
  const [globalState] = PublicKey.findProgramAddressSync(
    [Buffer.from("global_state")],
    program.programId
  );

  console.log(`\n🔑 Program Derived Addresses (PDAs):`);
  console.log(`Global State: ${globalState.toString()}`);

  // ==================== STEP 1: Initialize Protocol ====================
  console.log("\n" + "=".repeat(60));
  console.log("STEP 1: Initializing Protocol");
  console.log("=".repeat(60));

  try {
    const tx1 = await program.methods
      .initialize(200) // 2% early withdrawal penalty
      .accounts({
        globalState,
        authority: wallet.publicKey,
        treasury: treasury.publicKey,
        rewardPool: rewardPool.publicKey,
        systemProgram: SystemProgram.programId,
      })
      .rpc();

    console.log("✅ Protocol initialized!");
    console.log(`Transaction: ${tx1}`);

    const globalStateAccount = await program.account.globalState.fetch(globalState);
    console.log(`Early Withdrawal Penalty: ${globalStateAccount.earlyWithdrawalPenaltyBps / 100}%`);
  } catch (error) {
    console.error("❌ Error initializing protocol:", error);
    throw error;
  }

  // ==================== STEP 2: Create Mock Token Mints ====================
  console.log("\n" + "=".repeat(60));
  console.log("STEP 2: Creating Mock USDC and IDRX Token Mints");
  console.log("=".repeat(60));

  let usdcMint: PublicKey;
  let idrxMint: PublicKey;

  try {
    // Create mock USDC (6 decimals, like real USDC)
    usdcMint = await createMint(
      connection,
      wallet.payer,
      wallet.publicKey,
      null,
      6
    );
    console.log(`✅ Mock USDC created: ${usdcMint.toString()}`);

    // Create mock IDRX (6 decimals)
    idrxMint = await createMint(
      connection,
      wallet.payer,
      wallet.publicKey,
      null,
      6
    );
    console.log(`✅ Mock IDRX created: ${idrxMint.toString()}`);
  } catch (error) {
    console.error("❌ Error creating token mints:", error);
    throw error;
  }

  // ==================== STEP 3: Initialize Savings Token Mints ====================
  console.log("\n" + "=".repeat(60));
  console.log("STEP 3: Initializing Savings Token Mints");
  console.log("=".repeat(60));

  const CURRENCY_ID_USDC = 1;
  const CURRENCY_ID_IDRX = 2;

  const [sUsdcMint] = PublicKey.findProgramAddressSync(
    [Buffer.from("savings_mint"), Buffer.from([CURRENCY_ID_USDC])],
    program.programId
  );

  const [sIdrxMint] = PublicKey.findProgramAddressSync(
    [Buffer.from("savings_mint"), Buffer.from([CURRENCY_ID_IDRX])],
    program.programId
  );

  try {
    const tx2 = await program.methods
      .initializeSavingsMint(6)
      .accounts({
        savingsTokenMint: sUsdcMint,
        globalState,
        payer: wallet.publicKey,
        tokenProgram: TOKEN_PROGRAM_ID,
        systemProgram: SystemProgram.programId,
        rent: anchor.web3.SYSVAR_RENT_PUBKEY,
      })
      .rpc();

    console.log(`✅ sUSDC mint initialized: ${sUsdcMint.toString()}`);
    console.log(`Transaction: ${tx2}`);

    const tx3 = await program.methods
      .initializeSavingsMint(6)
      .accounts({
        savingsTokenMint: sIdrxMint,
        globalState,
        payer: wallet.publicKey,
        tokenProgram: TOKEN_PROGRAM_ID,
        systemProgram: SystemProgram.programId,
        rent: anchor.web3.SYSVAR_RENT_PUBKEY,
      })
      .rpc();

    console.log(`✅ sIDRX mint initialized: ${sIdrxMint.toString()}`);
    console.log(`Transaction: ${tx3}`);
  } catch (error) {
    console.error("❌ Error initializing savings mints:", error);
    throw error;
  }

  // ==================== STEP 4: Add Currency Configurations ====================
  console.log("\n" + "=".repeat(60));
  console.log("STEP 4: Adding Currency Configurations");
  console.log("=".repeat(60));

  const [usdcConfig] = PublicKey.findProgramAddressSync(
    [Buffer.from("currency"), Buffer.from([CURRENCY_ID_USDC])],
    program.programId
  );

  const [idrxConfig] = PublicKey.findProgramAddressSync(
    [Buffer.from("currency"), Buffer.from([CURRENCY_ID_IDRX])],
    program.programId
  );

  try {
    // Add USDC currency
    const tx4 = await program.methods
      .addCurrency(
        CURRENCY_ID_USDC,
        "USDC",
        600,  // 6% Lite APY
        800,  // 8% Pro Low APY
        1250, // 12.5% Pro Medium APY
        1750  // 17.5% Pro High APY
      )
      .accounts({
        globalState,
        currencyConfig: usdcConfig,
        baseTokenMint: usdcMint,
        savingsTokenMint: sUsdcMint,
        authority: wallet.publicKey,
        systemProgram: SystemProgram.programId,
      })
      .rpc();

    console.log(`✅ USDC currency added: ${usdcConfig.toString()}`);
    console.log(`   Lite APY: 6% | Pro Low: 8% | Pro Medium: 12.5% | Pro High: 17.5%`);
    console.log(`   Transaction: ${tx4}`);

    // Add IDRX currency
    const tx5 = await program.methods
      .addCurrency(
        CURRENCY_ID_IDRX,
        "IDRX",
        600,  // 6% Lite APY
        800,  // 8% Pro Low APY
        1250, // 12.5% Pro Medium APY
        1750  // 17.5% Pro High APY
      )
      .accounts({
        globalState,
        currencyConfig: idrxConfig,
        baseTokenMint: idrxMint,
        savingsTokenMint: sIdrxMint,
        authority: wallet.publicKey,
        systemProgram: SystemProgram.programId,
      })
      .rpc();

    console.log(`✅ IDRX currency added: ${idrxConfig.toString()}`);
    console.log(`   Lite APY: 6% | Pro Low: 8% | Pro Medium: 12.5% | Pro High: 17.5%`);
    console.log(`   Transaction: ${tx5}`);
  } catch (error) {
    console.error("❌ Error adding currencies:", error);
    throw error;
  }

  // ==================== STEP 5: Initialize Token Faucets ====================
  console.log("\n" + "=".repeat(60));
  console.log("STEP 5: Initializing Token Faucets for Testing");
  console.log("=".repeat(60));

  const [usdcFaucet] = PublicKey.findProgramAddressSync(
    [Buffer.from("faucet"), usdcMint.toBuffer()],
    program.programId
  );

  const [idrxFaucet] = PublicKey.findProgramAddressSync(
    [Buffer.from("faucet"), idrxMint.toBuffer()],
    program.programId
  );

  try {
    // Initialize USDC faucet (1000 USDC per claim, 1 hour cooldown)
    const tx6 = await program.methods
      .initializeFaucet(
        new anchor.BN(1000 * 1e6), // 1000 USDC per claim
        new anchor.BN(3600),        // 1 hour cooldown
        10                          // 10 claims per day max
      )
      .accounts({
        faucetConfig: usdcFaucet,
        tokenMint: usdcMint,
        authority: wallet.publicKey,
        systemProgram: SystemProgram.programId,
      })
      .rpc();

    console.log(`✅ USDC faucet initialized: ${usdcFaucet.toString()}`);
    console.log(`   1000 USDC per claim | 1 hour cooldown | 10 claims/day max`);
    console.log(`   Transaction: ${tx6}`);

    // Initialize IDRX faucet (15,000,000 IDRX per claim, 1 hour cooldown)
    const tx7 = await program.methods
      .initializeFaucet(
        new anchor.BN(15_000_000 * 1e6), // 15M IDRX per claim
        new anchor.BN(3600),              // 1 hour cooldown
        10                                // 10 claims per day max
      )
      .accounts({
        faucetConfig: idrxFaucet,
        tokenMint: idrxMint,
        authority: wallet.publicKey,
        systemProgram: SystemProgram.programId,
      })
      .rpc();

    console.log(`✅ IDRX faucet initialized: ${idrxFaucet.toString()}`);
    console.log(`   15,000,000 IDRX per claim | 1 hour cooldown | 10 claims/day max`);
    console.log(`   Transaction: ${tx7}`);
  } catch (error) {
    console.error("❌ Error initializing faucets:", error);
    throw error;
  }

  // ==================== DEPLOYMENT SUMMARY ====================
  console.log("\n" + "=".repeat(60));
  console.log("🎉 DEPLOYMENT COMPLETE!");
  console.log("=".repeat(60));

  console.log("\n📝 Important Addresses - Save These for Your Frontend:\n");
  console.log("Program Information:");
  console.log(`  Program ID:         ${program.programId.toString()}`);
  console.log(`  Global State PDA:   ${globalState.toString()}`);
  console.log(`  Treasury:           ${treasury.publicKey.toString()}`);
  console.log(`  Reward Pool:        ${rewardPool.publicKey.toString()}`);

  console.log("\nBase Token Mints (Mock Tokens):");
  console.log(`  USDC Mint:          ${usdcMint.toString()}`);
  console.log(`  IDRX Mint:          ${idrxMint.toString()}`);

  console.log("\nSavings Token Mints:");
  console.log(`  sUSDC Mint:         ${sUsdcMint.toString()}`);
  console.log(`  sIDRX Mint:         ${sIdrxMint.toString()}`);

  console.log("\nCurrency Configs:");
  console.log(`  USDC Config:        ${usdcConfig.toString()}`);
  console.log(`  IDRX Config:        ${idrxConfig.toString()}`);

  console.log("\nToken Faucets:");
  console.log(`  USDC Faucet:        ${usdcFaucet.toString()}`);
  console.log(`  IDRX Faucet:        ${idrxFaucet.toString()}`);

  console.log("\n" + "=".repeat(60));
  console.log("Next Steps:");
  console.log("1. Test the faucet by claiming tokens");
  console.log("2. Create a user account and savings goal");
  console.log("3. Test deposits, withdrawals, and streak bonuses");
  console.log("4. Integrate these addresses into your frontend/mobile app");
  console.log("=".repeat(60));

  // Save addresses to a JSON file for easy reference
  const addresses = {
    network: "devnet",
    cluster: connection.rpcEndpoint,
    programId: program.programId.toString(),
    globalState: globalState.toString(),
    treasury: treasury.publicKey.toString(),
    rewardPool: rewardPool.publicKey.toString(),
    tokens: {
      usdc: {
        mint: usdcMint.toString(),
        savingsMint: sUsdcMint.toString(),
        config: usdcConfig.toString(),
        faucet: usdcFaucet.toString(),
      },
      idrx: {
        mint: idrxMint.toString(),
        savingsMint: sIdrxMint.toString(),
        config: idrxConfig.toString(),
        faucet: idrxFaucet.toString(),
      },
    },
  };

  const fs = require("fs");
  fs.writeFileSync(
    "devnet-addresses.json",
    JSON.stringify(addresses, null, 2)
  );

  console.log("\n💾 Addresses saved to: devnet-addresses.json");
}

main()
  .then(() => {
    console.log("\n✅ Deployment script completed successfully!");
    process.exit(0);
  })
  .catch((error) => {
    console.error("\n❌ Deployment failed:");
    console.error(error);
    process.exit(1);
  });
